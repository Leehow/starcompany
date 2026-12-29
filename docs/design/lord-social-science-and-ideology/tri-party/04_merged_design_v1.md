# Merged Design v1: StarCompany 领主社会科学、四层活体思潮生态、封建核心-边缘契约、工业品扩展与飞升危机耦合架构

> **Stage 4 Synthesized Architecture (`04_merged_design_v1.md`)** — 综合 Party A（Host）与 Party B（Codex `gpt-6.3-astra`）两份完全盲写的 Stage 1 设计稿，并完整纳入用户追加的「飞升过程副产品 → 四大原生深空危机涌现耦合」核心需求。本稿将进入 Wave 2（`effort=high`）双盲对抗红队审查。

---

## 1. 跨模型对比矩阵（Party A vs Codex `gpt-6.3-astra`）

| 设计维度 | Party A (Host) | Party B (Codex `gpt-6.3-astra`) | 合并裁决与归属 |
|---|---|---|---|
| **武器与机械商品取舍** | 强烈建议加入 `machinery` + `armaments`，另加 `cultural_media` + `biomed_supplies`（12 行业 × 14 商品） | 强烈建议加入 `machinery` + `armaments`，另加 `knowledge_media` 挂在 `LightConsumer` 可切换产线，延后 `biomed_supplies`（10 行业 × 13 商品） | **综合采纳 12 行业 × 14 商品**（Party A 完整性 + Codex 物理守恒与零免费联产原则）：保留独立 `MediaPress`（`cultural_media`）与 `BiomedLabs`（`biomed_supplies`）以支持首都印务垄断、血汗矿星镇痛劳保及基因飞升/铁牙孢子危机前置土壤；严格采用 Codex 的机械资本存量 $K$ 折旧模型与军械拆解去重 BOM。 |
| **人口技能分层与守恒** | 在 `PlanetDevelopment` 存 `skilled_share_bp` 比例覆层，不改 `PlanetPopPool` | 在 `Planet × OriginCohort` 存 `[普通劳工, 识字劳动者, 技工, 研究人员]` 精确自然人数 + 真实教育转化方程 + 最大余数法 | **采纳 Codex 精确自然人四层分账与教育瓶颈方程，优化存储粒度**（按 `Planet` 级维护严格守恒的 4 阶层自然人数之和 `== PlanetPopPool.civilian_persons`，避免 `ship_cohorts` 膨胀；迁徙/征兵/复员按最大余数法+稳定 ID 破同分精确搬移）。 |
| **四层活体思想生态** | 四层宽容量（软上限 `8/16/10` + 领主第 4 层 `3..12` 槽），4 维哲学坐标层间张力，商路扩散 | 四层响应周期 `240/60/18/3` 月，每层 `>=64` 定义、稀疏 `BTreeMap` 无装备槽、区分采用率 $x$/抵制率 $r$/履约率 $f$、**有符号除法余数防深层冻结**、可版本化嫁接 `PracticeVersion` | **核心动力学采纳 Codex，保留 Party A 层间张力与区域政令抓手**：采用 `τ = 240/60/18/3` 月、稀疏活跃映射（无硬槽上限，仅互斥项共享人口份额 + `x < 50 && spark == 0` 惰性清理防 400 年膨胀）、有符号余数累积、版本化嫁接；结合 Party A 的 4 维哲学轴向层间撕裂度与第 4 层 `CapitalCore / PeripheryFiefs / EmpireWide` 区域定向政令。 |
| **社会科学院与零心算 UX** | `Survey → Hypothesis → Pilot → Graft/Steer`；三栏白话诊断卡 | `Survey → Hypothesis → Pilot → Replicate → Rollout/Patch`；**匹配对照星双重差分（DiD）去噪**；**编译期隔离 `&SeatObservation` 预览接口**；🟢🔴🟠⚪ + 一键行动按钮卡片 | **全面采纳 Codex 的 DiD 对照实验归因、编译期 `&SeatObservation` 零泄漏预览契约与四色图标行动卡**，叠加 Party A 的“贵族赞成/反对名单与 10–20 年远期结构预警”。 |
| **凡尔赛首都集权契约** | `CapitalSyndicatePool` 优先股分红（SFC 闭环）+ 封地劳工依附 + 逐个统战安家金 + 叛乱瞬间冻结没收 | 指出 `patrimony.rs` 单持仓局限，设计独立 `CapitalCompact` 多受益人唯一键 `(FirmId, Generation, CompactId, BeneficiaryId)`、明确股权款付给 `Households` 防双重计现、亏损零保底、含任期/罢免风险的整数 LUT 折现 `ΔV_a` | **全面采纳 Codex 的 `CapitalCompact` 精确账本与代际/清算不变量，合并 Party A 的逐个统战安家金、外围封地劳工依附/海关检疫开关与叛乱自动没收条款**。 |
| **7 国自洽演化 AI** | 5 项地理禀赋特征 + 试点试错 + 制度协同对齐器 | 每季度从 `SeatObservation` 生成最多 8 套完整政策组合包，先过硬约束过滤再比较带切换成本与不确定惩罚的目标函数 `J`，连续两次胜出才切换（滞回防抖），严禁按 `empire_id` 写死 | **全面采纳 Codex 的“完整政策组合包 + 硬约束过滤 + 双周期滞回防抖”求解框架**，结合 Party A 的“母国 `Corp` 黄金物理赛道联动”驱动 7 国向机械/基因/灵能/启蒙等路线自然分化。 |
| **后期飞升与四大原生危机耦合** | 预留 4 条 `AscensionSignal` 钩子 | 预留持续达标 + 滞回的 `AscensionSignal` 与 `PhaseTransitionHook` | **按用户最新诉求升级合并**：将 `AscensionSignal` 扩展为**双轨信号（正轨相变进度 × 失控反噬风险）**，直接因果耦合现有 [`wild_factions.rs`](file:///Users/haoli/leehow/code2/star/crates/sc-core/src/v2/wild_factions.rs) 的四大原创野生危机（机械→`硅枢铸炉修会`、基因→`铁牙孢子战帮`、灵能→`织星古舟遗裔`+`裂隙熵蚀战团`）。 |

---

## 2. 统一架构与模块契约

### 2.1 三层解耦与代码落位

```mermaid
flowchart TB
    subgraph L1["Layer 1: data/v2/ (纯整数 JSON · 零浮点)"]
        J1["economy/macro_and_sectors.json<br/>14商品 · 12行业配方 · 机械CapEx与21兵种军械BOM"]
        J2["society/practices_and_strata.json<br/>四层>=64可扩展实践定义 · 哲学轴坐标 · 教育/传播/嫁接条款"]
        J3["society/compact_and_ascension.json<br/>首都契约参数 · 飞升相变门槛 · 四大原生危机反噬触发矩阵"]
    end

    subgraph L2["Layer 2: scripts/v2/ (确定性 Lua 5.4.7 · 0日级调用)"]
        S1["society/ecology.lua<br/>本土萌芽 · 吸引力 · 抵制目标 · 层间张力 · 嫁接重算"]
        S2["society/academy.lua<br/>只读沙盒预判 · DiD实验归因 · 四色白话诊断卡"]
        S3["society/compact.lua<br/>贵族/总督整数LUT折现ΔV_a · 优先分红顺位 · 违约清算"]
        S4["society/strategy_ai.lua<br/>7国季度组合包求解 · 滞回切换 · 飞升与危机反噬评估"]
        S5["formulas/baked_society.lua<br/>启动一次性烘培进Rust LUT（零日级Lua）"]
    end

    subgraph L3["Layer 3: crates/sc-core/src/v2/society/ (多核纯整数 Rust + SFC)"]
        M1["state.rs & strata.rs<br/>4阶层自然人守恒 · 教育瓶颈管道 · 稀疏BTreeMap生态"]
        M2["propagation.rs<br/>归一化商路/舰城/行商有向图扩散 · 有符号余数累积"]
        M3["academy.rs<br/>调研/假设/对照试点/嫁接版本管理 · 编译期SeatObservation隔离预览"]
        M4["compact.rs<br/>CapitalCompact多受益人优先权益登记 · 原子分红与I4清算"]
        M5["ascension_crisis.rs<br/>AscensionSignal + BlowbackRisk → wild_factions.rs 因果危机接口"]
    end

    J1 & J2 & J3 --> S1 & S2 & S3 & S4 & S5
    S1 & S2 & S3 & S4 & S5 --> M1 & M2 & M3 & M4 & M5
    M1 & M2 & M3 & M4 & M5 <--> Core["corporate_market / planetary / ground_warfare / policy / governance / rebellion_regime / wild_factions"]
```

### 2.2 单一权威命令、编译期零泄漏预览与投影契约
在 `crates/sc-core/src/v2/types.rs` 新增嵌套命令变体 `SeatCommand::Society(SocietyCommand)`（全量同步 `kind_name()`、`schema_catalog()`、`sc-cli` 与 `web/js/`）：

```rust
pub enum SocietyCommand {
    /// 派遣社会科学院田野调研（支出 Polity -> Households，并采购适量 cultural_media）
    Survey {
        target_planet_id: Option<PlanetId>,
        target_foreign_polity_id: Option<PolityId>,
        focus_strata: Vec<CivilStratum>,
        budget_cr: i64,
    },
    /// 登记理论假设并可选挂载嫁接修订条款
    RegisterHypothesis {
        base_practice_id: String,
        amendments: Vec<String>,
        target_scope: PolicyScope,
    },
    /// 在指定试验星开启真实社会试点（自动或指定低溢出对照星跑 DiD）
    StartPilot {
        hypothesis_id: String,
        treatment_planet_id: PlanetId,
        control_planet_id: Option<PlanetId>,
        budget_cr: i64,
        months: u8, // 2..=6
    },
    /// 试点期中/结束后打补丁形成新版本（新版本不继承旧实验结论，防止伪造背书）
    AmendPracticeVersion {
        hypothesis_id: String,
        new_amendments: Vec<String>,
    },
    /// 调整某实践或第 4 层政令的引导姿态（催化/中立/压制/区域定向推行，带月度预算上限）
    SetSteeringOrDecree {
        version_id: String,
        posture: SteerPosture, // Catalyze | Neutral | Suppress | EnactDecree | Suspend
        scope: PolicyScope,    // EmpireWide | CapitalCore | PeripheryFiefs | Planet(PlanetId)
        monthly_budget_cap_cr: i64,
    },
    /// 发起或调整凡尔赛首都核心-边缘契约（含垄断行业清单、优先分红率上限、外围劳工与检疫条款、可选定向安家金）
    OfferCapitalCompact {
        monopoly_sectors: Vec<FirmSector>,
        preferred_pool_cap_bp: u16,
        governor_rebate_bp: u16,
        periphery_labor_attachment: bool,
        customs_ideology_quarantine: bool,
        target_beneficiaries: Vec<CompactInvite>, // 可全员签发或逐家统战（带 sweetener_cr）
        expiry_months: u16,
    },
    /// 提前终止某项契约或紧急制动高风险飞升试点以压低危机反噬
    EmergencyBrakeAscension {
        route_id: String,
        quarantine_budget_cr: i64,
    },
}
```

- **编译期 `vtruth` 隔离预览端点**：`POST /api/v2/society.preview` 与 `sc-cli society-preview` 调用纯只读函数：
  `pub fn preview_society(obs: &SeatObservation, cmd: &SocietyCommand, horizon_months: u16) -> Result<SocietyPreview, CoreError>`
  签名在类型层面彻底隔离 `&WorldV2`，绝不可能泄露隐藏物理真值、未揭露总督贪腐或未侦破地下密约！
- **投影与增量推送**：`SeatView.society` 包含 `ecology`（四层主流节点 + 前 3 民间新苗头 + 层间红/绿张力连线）、`academy`（活跃调研/试点/DiD 四色白话诊断卡）、`compact`（首都契约收益与各贵族/总督算账表态）、`bottlenecks`（教育/机械/军械/医药/典籍前 3 瓶颈）、`ascension`（四条飞升相变进度与危机反噬预警灯），并强制在 `diff_seat_views` 登记脏段检测。

### 2.3 主循环严格无环执行时序（`engine.rs`）
- **每日 Tick（`DailyLuaCalls == 0`）**：仅按到期日触发已排期调研/试点完成通知与状态切换（`O(1)` 索引扫描，耗时 `< 15 µs`）。
- **月末宏观边界（`day % 30 == 0`）**（彻底杜绝同月因果环）：
  1. **Phase S0（冻结与预算准备）**：在 `planetary::settle_planetary_economy_month` 前，冻结上月思潮分布，处理到期契约/批准政令/调研试点预算；由上月实践状态生成本月消费篮子权重、教育招生意向、机械自动化意向、军械治安/募兵需求与首都专营建厂约束。
  2. **Phase S1（统一市场出清）**：复用现有 `corporate_market.rs` 空间注水出清结算全部 14 种商品的产量、价格、运费、关税与工资。
  3. **Phase S2（SFC 利润与首都优先分配）**：在 `settle_post_tax_dividends_capex_and_ma` 内先结 `Corp` 与母公司股权，再由 `compact.rs` 按约定上限向签约 `NobleHouse` / `GovernorEstate` 支付优先分红，余额归普通权益；企业购入 `machinery` 计入资本存量 $K$ 并扣除折旧与备件维修。
  4. **Phase S3（事后状态演化）**：在 `policy::settle` 与 `governance::settle_governance_month` 后，根据本月**已实现**的真实购买力、教育产出、缺货、战损与商流权重，并行计算 4 阶层自然人转化、四层活体思潮演化（带余数累积）、抵制更新与层间张力，按排序键主线程提交。
  5. **Phase S4（实验 DiD 归因、飞升/危机钩子与下月 AI）**：结算活跃试点对照星 DiD 报告；更新 `AscensionSignal` 与 `BlowbackRisk` 并按危机门禁通知 `wild_factions.rs`；季度边界运行 7 国 AI 组合包求解。

---

## 3. 核心算法、数据结构与正确性不变量

### 3.1 `12 行业 × 14 商品` 扩展矩阵与实物守恒

保留原有 8 行业 × 10 商品，新增 **4 个语义纯粹的独立行业与 4 种核心商品**（严禁免费联产，严禁改动 `Corp` 星舰制造 BOM）：

| 新增行业 (`FirmSector`) | 产出商品 | 每 scale 月投入 → 产出 | 核心技能门槛 | 核心消费与政治经济功能 |
|---|---|---|---|---|
| `MachineWorks` *(精密机械厂)* | `machinery` *(工业机械)* | `alloys 5 + composites 2 + superconductors 1 + energy 5` → `6` | 技工 `>= 50%` | 企业 CapEx 扩产与维护备件、少人富矿星自动化替人（存量 $K$）、首都对边缘资本品剪刀差、硅基飞升物质底座 |
| `OrdnanceWorks` *(军械兵工厂)* | `armaments` *(陆战军械)* | `alloys 5 + armor_plate 2 + superconductors 1 + energy 4` → `8` | 技工 `>= 35%` | 21 兵种陆军/跳帮招募与补员 BOM、内部治安镇压耗材、叛乱武装硬门槛（缺械战力大降但仍可罢工破坏）、军火出口与代理战争 |
| `BiomedLabs` *(医药生科厂)* | `biomed_supplies` *(医药生科)* | `food 6 + rare_gas 3 + energy 4` → `10` | 技工 `>= 45%` | 血汗矿星劳保镇痛压制工伤疲劳、高战损部队恢复与生育率增长、`GenePaladin` 与基因飞升/孢子危机物质底座 |
| `MediaPress` *(资讯印务署)* | `cultural_media` *(资讯典籍)* | `minerals 3 + composites 2 + energy 4` → `12` | 识字+技工 `>= 55%` | 教育管道教材燃料、思想跨星传播媒介、首都印务垄断/审查抓手、跨国倾销和平演变武器、启蒙与灵能共鸣底座 |

- **机械资本存量与替人方程（纯整数 `i128`）**：
  - 企业普通扩产保留**低效率高劳力应急施工路径**（保证零机械库存时经济永不死锁）；设备化扩产消耗 `machinery` 累加资本存量 $K$（每月按利用率折旧，维修消耗机械备件）。
  - 单厂实际月产出上限：
    $$Q = \min\Big(Q_{\text{site}},\, Q_{\text{inputs}},\, a \cdot L_{\text{raw}} + b \cdot \min(K,\, c \cdot L_{\text{skilled}},\, E / e)\Big)$$
    设备只能替代部分低端岗位，且受技工人数 $L_{\text{skilled}}$、电力 $E$ 与矿藏 $Q_{\text{site}}$ 硬上限约束；企业自主比较设备全寿命折旧维修成本与节约工资，故**少人富矿星天然拥抱自动化，低薪人稠星可能主动保留血汗人工**！
- **军械 BOM 去重与实物守恒**：
  - 21 兵种的 `batch_bom` 拆为 `armaments`（通用轻重军械）+ 兵种专属特种料（如装甲车额外耗 `armor_plate`、`GenePaladin` 额外耗 `biomed_supplies + rare_gas`），**从原配方中扣除已折入 `armaments` 的基础合金/超导**，防止双倍抬高陆军造价。
  - 军械与机械严格满足实物守恒：`期初 + 生产 + 调入 == 期末 + 消耗 + 战损/折旧 + 调出`（在途单列），断供仅限制新募/补员与执法强度，不让现有部队瞬间蒸发。

### 3.2 四阶层自然人守恒与教育瓶颈管道
在每颗 `PlanetNode` 上维护与 `PlanetPopPool.civilian_persons` 逐人守恒的 4 阶层自然人数（无需修改 `ShipOriginCohort` 结构）：
```rust
pub struct PlanetCivilStrata {
    pub unskilled_persons: i64,   // 普通依附劳工（矿/农/血汗轻工）
    pub literate_persons: i64,    // 识字劳动者（现代轻工/印务/军械/议政市民）
    pub skilled_persons: i64,     // 高级技工（高科/机械/生科/船厂精密车间）
    pub researcher_persons: i64,  // 科研与学者阶层（学院/部件商/社会实验骨干）
}
// 不变量：unskilled + literate + skilled + researcher == pop_pool.civilian_persons
```
- **真实教育转化方程（按月逐阶向上转化）**：
  $$n_{\text{step}} = \min\!\Big(\text{申请意愿人数},\, \text{师资与学宫容量},\, \lfloor M_{\text{media}} / q \rfloor,\, \lfloor B_{\text{edu}} / c \rfloor,\, \text{可脱产劳力上限}\Big)$$
  转化严格执行 `from -= n; to += n`；征兵、复员、殖民迁徙与战损按**最大余数法 + 稳定阶层序破同分**同步缩放，确保任何时刻 `sum == civilian_persons`（`0 persons` 漂移）。
- 资金仍在 `AccountId::Households(PolityId)` 单一总账内，阶层收入与消费作为总账的精确子视图汇总（之和 `== Households` 流量），杜绝双份余额。

### 3.3 四层宽容量活体思想生态、余数防冻结与版本化嫁接
- **四层纵深与响应周期**：
  - `L1 OntologyFaith`（世界观与终极信仰，基准惯性 $\tau_1 = 240$ 月）
  - `L2 CultureEpistemology`（文化风尚与求知传统，$\tau_2 = 60$ 月）
  - `L3 PoliticalIdeology`（政治意识形态与阶层契约，$\tau_3 = 18$ 月）
  - `L4 InstitutionalDecree`（领主治理政令与引导工具，$\tau_4 = 3$ 月，支持 `EmpireWide / CapitalCore / PeripheryFiefs / Planet` 定向生效）
- **宽容量稀疏生态（无僵硬装备槽）**：每层支持 `>= 64` 个可扩展 JSON 定义；每颗星球按阶层维护稀疏 `BTreeMap<PracticeVersionId, AdoptionEntry>`（仅显式声明 `exclusive_group` 的互斥实践共享 `10_000 bp` 人口容量，其余允许同一人群叠加多种文化/专业思潮；采用率 `< 50 bp` 且无活跃火花/预算时自动稀疏回收防百年膨胀）。
- **归一化传播与防冻结演化方程**（令 $B = 10\_000$）：
  1. 跨星传播输入：由上月真实商流（`DomesticFill`）、`TradePact`、`VoyagerDynasty` 与 `SpaceCity` 停港构成归一化有向权重 $w_{ji}$：
     $$D_{i,m} = \frac{\sum_j w_{ji} x_{j,m}}{\max(1, \sum_j w_{ji})} \cdot \text{MediaAfford}(i, m) \cdot (1 - \text{Quarantine}(i))$$
  2. 由 Lua `society/ecology.lua` 依据真实工资差、缺货、伤亡、阶级利益与上下层 4 维哲学轴冲突度（`layer_tension_bp`），计算本土萌发 $s$、吸引力 $u$、抵制目标 $r^*$、退出倾向 $q$（均落在 `[0, B]`），读取当月实际履约率 $f$：
     $$p = \frac{\max(s, D) \cdot u \cdot f \cdot (B - r)}{B^3}, \quad \text{num} = (B - x) \cdot p - x \cdot q + \text{rem}_{\text{prev}}$$
     $$\Delta x = \text{trunc\_div}(\text{num}, B \cdot \tau), \quad \text{rem}_{\text{next}} = \text{num} - \Delta x \cdot B \cdot \tau, \quad x' = \operatorname{clip}_{[0,B]}(x + \Delta x)$$
     **有符号余数 `rem` 跨月保留**，彻底根治深层 `L1`（$\tau = 240$）因整数截断永久冻结的工程暗坑！
  3. **版本化嫁接（`PracticeVersion`）**：领主可通过试点修订创建 `PracticeVersion { base_id, amendments, requirements, behaviors }`（如将「强制脱产识字」改为「矿区雇主赞助夜校」，或将「基因改造」与「传统创世信仰」神学嫁接以降低 `LayerFriction` 65% 但降低极端效率上限 25%）；新版本拥有独立 `version_id`，**严禁继承旧版本试点报告**。
  4. **创新气候单源对接**：`patent_ecosystem::PolityPrivateInnovationClimate` 直接读取真实的 `researcher_persons`、企业研发开支与研究服务履约率，严禁在既有 `private_rd_efficiency_bp` 上再叠加额外思潮乘法 Buff！

### 3.4 社会科学院 DiD 试点实验与零心算诊断卡
- **真实对照实验（Difference-in-Differences）**：
  - 试点星 $T$ 在 `2..=6` 月内真实接入候选 `PracticeVersion` 运行；系统自动匹配或允许玩家指定条件最相近、且与 $T$ 贸易溢出最弱的对照星 $C$。
  - 实验结束时计算净处理效应：
    $$\hat\Delta = (Y_{T,\text{后}} - Y_{T,\text{前}}) - (Y_{C,\text{后}} - Y_{C,\text{前}})$$
  - 若试点期间 $T$ 或 $C$ 发生战争占领、航道封锁或贸易溢出超阈值，自动把证据等级从 `ControlledPilot` 降级为 `DescriptiveOnly` 或 `Confounded`，绝不向玩家伪造确定结论。
- **人类零心算四色白话诊断卡（预览与实验报告统一格式）**：
  - 🟢 **实测/预期正向收益**（具体人头、利润或产出范围，标明受益阶层）
  - 🔴 **阶层抵制与反噬**（明确点名哪家贵族/矿主/工匠受损多少钱、预计抵制率）
  - 🟠 **物理与传播瓶颈**（如 `cultural_media` 覆盖仅 43%、缺师资、或与第 1 层信仰冲突）
  - ⚪ **证据边界与 15 年结构隐患预警**（如外围低薪易遭外国思潮渗透、首都封锁断料风险）
  - **底部一键直达抉择按钮**：如 `[采购/补贴典籍]` / `[嫁接为夜校/首都限定版]` / `[发起首都分红赎买]` / `[暂缓试点]`。

### 3.5 凡尔赛首都核心-边缘契约（`CapitalCompact` · 100% SFC 守恒）
- **独立多受益人权益登记（不破坏现有 `patrimony.rs` 地方持股）**：
  ```rust
  pub struct CompactClaimKey {
      pub firm_id: String,
      pub generation: u32,
      pub compact_id: String,
      pub beneficiary: AccountId, // NobleHouse(id) 或 GovernorEstate(id)
  }
  pub struct CompactClaim {
      pub residual_bp: u16,     // 认购剩余权益占比
      pub priority_cap_bp: u16, // 优先分红封顶比例
      pub expiry_month: u32,
      pub forfeited: bool,
  }
  ```
- **严格 SFC 资金闭环**：
  1. 签约认购首都特许企业剩余股权时，价款由 `NobleHouse` / `GovernorEstate` 直接转入 `Households(PolityId)`（**绝不重复计入企业现金**）；若领主提供统战安家金，严格走 `Polity -> NobleHouse/GovernorEstate`。
  2. 月结企业税后利润分配顺位：`Corp` 股权 → 母公司股权 → 从剩余可分配利润 $R$ 按 `priority_cap_bp` 原子转入各有效签约 `NobleHouse` / `GovernorEstate` → 余额归普通股东；**亏损月无保底、无无限累积欠息**。
  3. **多期整数 LUT 折现自利判断**：每个贵族（长周期、含世袭继承与地方船厂机会成本）与总督（短周期、含任期与罢免风险）独立在 `compact.lua` 计算净现值增益：
     $$\Delta V_a = -P_a + \text{Sweetener}_a + \sum_{t=1}^{H_a} \frac{\Delta \text{Div} + \Delta \text{Rent} + \Delta \text{WageSaving} - \Delta \text{LostLocalProfit} - \Delta \text{BlockadeRisk}}{(1 + d_a)^t}$$
     仅当 $\Delta V_a > 0$ 时自愿签约并遵守外围禁建高阶/军械厂条款、主动压制封地启蒙读物！
  4. **黄金枷锁与依法清算**：一旦签约贵族转为 `HouseStance::Revolting`，其全部 `CompactClaim` 立即 `forfeited = true` 停发分红并回归可配售池；首都割让、企业 `generation` 重组或转入 `ParliamentaryRepublic` 时逐项原子清算并严格执行 I4 关户，零幽灵账户。

### 3.6 飞升相变信号 × 四大原生深空危机因果耦合（`ascension_crisis.rs`）
将后期飞升接口与现有 [`wild_factions.rs`](file:///Users/haoli/leehow/code2/star/crates/sc-core/src/v2/wild_factions.rs) 的四大原创野生阵营及 [`crisis_budget.rs`](file:///Users/haoli/leehow/code2/star/crates/sc-core/src/v2/crisis_budget.rs) 统一槽位预算彻底打通：

```rust
pub struct AscensionRouteState {
    pub route_id: String,               // "silicon_forge" | "bio_evolution" | "noosphere_resonance" | "cosmopolitan_ark"
    pub layer_coverage_bp: u16,         // 跨 L1-L3 对应标签思潮覆盖度
    pub material_intensity_bp: u16,     // 对应工业品与巨企物理前沿达标度
    pub sustained_months: u16,          // 持续达标月数（带滞回退出）
    pub blowback_pressure_bp: u16,      // 0..=10_000 失控反噬压力（由急进试点、层间撕裂与缺监管累积）
    pub crisis_stage: AscensionCrisisStage, // Dormant | Rumor | OutbreakTriggered | Contained
}
```

**三条极端飞升路线的真实因果危机反噬（100% StarCompany 原创命名、零外部 IP、零金钱/人类人口漂移）**：
1. **硅基/机械飞升过程失控 → 智械裂变 / `硅枢铸炉修会`（`SilicantConcord`）星系级崛起**：
   - **触发因果**：当某国推进 `silicon_forge` 路线且出现高 `machinery` 自动化密度 + 急进神经义体/算法统制试点未做安全嫁接导致 `blowback_pressure_bp >= 7500` 时，本国高机械星系爆发**智械教派觉醒**——唤醒或大幅升格 `SilicantConcord`（获得额外锻炉星系据点与高阶硅基舰群配额），迅速演化成席卷星域的星系级机械神教大威胁！
2. **基因/血肉飞升副产品泄漏 → `铁牙孢子战帮`（`IronfangHolds`）孢子大蔓延与内卷进化**：
   - **触发因果**：当某国推进 `bio_evolution`（高 `biomed_supplies` + `GenePaladin` / 矿工亚种基因改造试点失控）时，**共生生物孢子副产品泄漏**并随商船/劫掠航线播撒至周边行星！激活或爆发升级 `IronfangHolds`：
     - **四处撒孢子繁衍**：凡遭其劫掠或未及时净化的航道星系持续累积 `spore_infestation_bp`，超阈值自发孵化新战帮小队；
     - **互斗内卷越打越强**：为 `IronfangHolds` 引入有硬封顶的 `warband_infighting_tier`（`1..=5`，严守单舰属性上限防复利爆炸），战帮之间周期性自相残杀淘汰弱者，使幸存核心战团不断晋升为高战力精锐头目！
3. **灵能/心智飞升共振过载 → 吸引 `织星古舟遗裔`（`StarweaveCourt`）穿梭打击 + 撕裂引来 `裂隙熵蚀战团`（`InversewakeCovenant`）**：
   - **触发因果**：当某国推进 `noosphere_resonance`（高 `L1` 神秘信仰 + 高 `cultural_media` + 集体心智共振实验过载）向深空发出超强灵觉信标时：
     - 惊动古老隐世的 `StarweaveCourt` 跨星域穿梭直扑信标星系发动先发制人打击（强化 `ProphecyStrike`，仍严格遵守 `18,000` 星织灵魂守恒！）；
     - 若该国同时存在高 `layer_tension_bp` 或外围低幸福血汗星球，共振撕裂亚空间并在低幸福星系打开裂隙放出 `InversewakeCovenant`！
- **危机开关与兼容性**：`data/v2/world/` 提供 `wild_crisis_origin_mode`（默认 `"hybrid_ascension_and_frontier"`：保留早期低烈度边疆前哨兼容旧单测，同时允许任何文明的飞升反噬把对应野生阵营直接催化升级为星系级大危机，且全部受 `crisis_budget.rs` 槽位与 Y045 末星守卫硬保护）。

### 3.7 7 国季度组合包演化 AI（零作弊、高自洽、真分化）
- 每季度（每 3 个月）在 Rayon 并行槽位中，基于纯只读 `SeatObservation` 由 `society/strategy_ai.lua` 生成最多 **8 套完整协同政策组合包**（联合打包：拟试点实践 + 税率/关税倾向 + 教育与工业品补贴 + `CapitalCompact` 方案 + 议会/封建路线）。
- 先经硬安全门槛过滤（财政不断流、粮食不断底、遵守议会已授权限、供应链可行），再按王朝特质权重评估：
  $$J = \sum_k w_k \Delta Y_k - \lambda \cdot \text{LayerTension} - \mu \cdot \text{BlowbackRisk} - C_{\text{switch}} - C_{\text{uncertainty}}$$
- **双周期滞回防抖**：除战时断供应急外，候选方案必须连续两次季度评估严格胜过现行方案且覆盖切换成本才执行转向；证据不足时优先派 `Survey` / `StartPilot` 获取实证样本。严格禁止按 `empire_id` 写死固定剧本！

---

## 4. 关键决策日志（Decision Log）

| 决策项 | 采纳方案 | 拒绝方案 | 核心依据 |
|---|---|---|---|
| **工业品扩展粒度** | **12 行业 × 14 商品**（独立增设机械、军械、医药生科、资讯印务） | ① 延后医药、资讯并入轻工（10 行业 × 13 商品）；② 细分轻/重武器与农/矿机械（20+ 商品） | 独立 `MediaPress` 是“首都印务垄断 + 外围愚民血汗星”的必要抓手；独立 `BiomedLabs` 是血汗劳保与基因飞升/铁牙孢子危机前置底座；12 行业 6 核并行增量可控（`< 5ms/月`），且避免过度碎片化。 |
| **人口技能分层存储** | 行星级 4 阶层精确自然人分账（`sum == civilian_persons`） | ① 仅存 `bp` 比例覆层（缺少真实教育人数流）；② 塞进每艘船的 `ShipOriginCohort`（复杂度过高） | 既实现 100% 自然人守恒与真实教育瓶颈方程 `n = min(...)`，又不侵入破坏 `ship_cohorts.rs`。 |
| **思潮插槽上限与数值防冻** | 稀疏 `BTreeMap` 无装备槽 + 有符号余数累积 + 休眠清理 | 固定 `1/2/2/3` 窄槽或无余数整除 | 满足后期极端飞升多思潮集群叠加，同时解决 `τ=240` 深层整数截断永冻 Bug 和 400 年内存膨胀。 |
| **试点归因与预览隔离** | 匹配对照星 DiD 归因 + 编译期 `&SeatObservation` 只读预览 | 直接用试点星单星前后差或传 `&WorldV2` 给预览函数 | 剥离战争/涨价干扰，从 Rust 类型系统杜绝 `vtruth` 泄密。 |
| **飞升危机载体** | 因果耦合现有 `wild_factions.rs` 四大原创阵营 | 另起炉灶新建 3 套独立危机派系 | 复用已有 27 种异星舱室、12 种专属陆战兵种、`crisis_budget.rs` 槽位保护与零漂移守恒框架，世界观浑然一体。 |

---

## 5. 待 Wave 2 盲红队重点轰炸的开放风险

请 Wave 2 盲审团队（Host 与 Codex `gpt-6.3-astra` `effort=high`）重点围绕以下高危攻击面展开破拆：
1. **12 行业 × 14 商品对前 20 年船厂与宏观经济平衡的冲击**：新增 4 个消耗 `alloys / composites / superconductors / rare_gas` 的行业，会不会抽干开局中小国的星舰合金/超导供给导致造船巨企停产或船价暴涨？
2. **首都契约（`CapitalCompact`）与现有 `patrimony.rs` / `exchange.rs` / 议会转制 / 战时封锁的交互漏洞**：多方股权叠层、首都被攻陷或转入 `ParliamentaryRepublic` 时的清算原子性、以及是否存在贵族刷安家金套利漏洞？
3. **DiD 试点实验在早期仅有 2–3 颗星球的小国是否根本找不到低溢出对照星**，导致前期实验系统形同虚设或误导玩家？
4. **飞升反噬触发四大野生危机与既有 `WILD_WAKE_MONTH = 36` 及 Y045 噬星虫潮叠加时**，会不会出现“虫潮 + 机械神教 + 铁牙孢子 + 裂隙战团”四重暴击把 7 国全灭，或者反过来因条件太苛刻 100 年压测里一次都不触发？
5. **四层稀疏生态 + 教育管道 + 4 新商品注水出清** 在 100 年（`36,000` 天）与 400 年（`144,000` 天）压测下的真实性能预算与无界增长风险。
