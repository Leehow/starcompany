# Final Hardened Design: StarCompany 领主社会科学、四层活体思潮生态、封建核心-边缘契约、工业品扩展与飞升危机耦合架构

> **Stage 6 Final Hardened Specification (`06_final_design.md`)** — 经 Host (Party A) 与 Codex (`gpt-6.3-astra`, Wave 1 `medium` 盲写 + Wave 2 `high` 盲红队审查) 两波跨模型对抗闭环，100% 闭环全部 `BLOCKER`、`MAJOR` 与 `MINOR` 缺陷后的最终可实施规范。

---

## 1. 红队审查闭环矩阵（Review Closure Matrix）

下表逐项闭环 Party A（[`05_review_party_a.md`](05_review_party_a.md)）与 Codex `gpt-6.3-astra`（[`05_review_codex.md`](05_review_codex.md)）的全部缺陷：

| 缺陷编号与来源 | 严重度 | 核心问题 | 处置状态 | 最终硬化方案（对应章节） |
|---|---|---|---|---|
| **Codex B1** | `BLOCKER` | `ground_warfare.rs:2015–2049` 对缺货执行 `avail.min(required)` 导致零军械仍可招募；21 兵种仅 7 种为人类可募 | **Accepted & Fixed** | 仅迁移 `is_human_recruitable` 的 7 个人类兵种 BOM；招募前生成原子 `RecruitmentQuote` 联合校验库存/现金/预备役/训练容量，失败零写入；跳帮复用已装备部队零重复扣械；军械实存接入 `parliament_rebellion.lua:359` 武装支柱判定（`§3.1`）。 |
| **Codex B2 + Party A B3** | `BLOCKER` | `patrimony.rs:47–51` 与独立 `CapitalCompact` 叠层导致剩余股权超售 `>100%`；流官短任期套取安家金；契约到期误关仍有资产的家族账户 | **Accepted & Fixed** | 建立按 `(FirmId, Generation)` 索引的**唯一剩余权益登记表**，硬守恒 `local_patrimony_bp + compact_bp + household_bp == 10_000`；优先分红总池硬封顶 `<= 4_500 bp` 税后剩余净利 `R`；流官契约绑定 `ProvincialSeat(planet_id)`，安家金分 12 月随履约发放且续约不重复领；I4 关户仅在账户净资产与持仓全空时触发（`§3.5`）。 |
| **Codex B3 + Party A M3** | `BLOCKER` | 仅靠目的地比例重算复员/迁徙人群技能会破坏技能守恒或凭空造研究人员；多处源码直写人口池 | **Accepted & Fixed** | 收口单一权威 `strata::move_persons()`，在训练/预备/在役/复员/迁徙旁表保留聚合 4 阶层自然人向量及来源关联，严禁按目的地比例重建技能；新生人口进 `unskilled`，月度教育读月初快照且每人每月最多晋升 1 级（`§3.2`）。 |
| **Codex B4** | `BLOCKER` | 两步整除导致深层 `p=0` 永冻；L1 单月 `41bp < 50bp` 清理线被反复清空；互斥组 `clip` 超容；Lua `//` 与 Rust `/` 负除语义分歧 | **Accepted & Fixed** | 合并为单次 `i128` 乘积并保留带符号 `i128` 余数，由 Rust 提供唯一向零截断宽整数算子（跨语言边界单测锁死）；互斥组先统一结退出再按剩余容量分配流入；仅当 `x==0 && spark==0 && rem==0 && budget==0` 连续 6 月才回收；补齐 `r -> r*` 余数更新（`§3.3`）。 |
| **Codex B5** | `BLOCKER` | 拟议月结顺序未对齐 `engine.rs:3570–3654` 真实拓扑，同月占领/转制会污染试点归因 | **Accepted & Fixed** | 精确锚定既有 `engine.rs` 各函数前后插入点，明确每项状态产出属于 `t` 期还是 `t+1` 期；所有权/政体变动之后再结算实验报告与危机信号；季度 AI 产出并入既有 `monthly_cmds` 仲裁（`§2.3`）。 |
| **Codex B6 + Party A B4 & M2** | `BLOCKER` | 多国触发机械反噬叠军力绕过 `crisis_budget.rs:311–352` 半槽；与 Y045 虫潮撞车；需保 `Starweave` `18,000` 灵魂守恒与 `Ironfang` 零复利 | **Accepted & Fixed** | 飞升反噬绝不直接刷舰队/据点，仅提交 `CrisisIntent` 给统一危机导演按阵营合并压力、校验半槽与冷却；虫潮高潮期仅允许肇事国本土 `1 half-slot` 局部爆发，非高潮期才允许 `2 half-slot` 升格；严格锁定 `STARWEAVE_TOTAL_SOULS == 18_000` 与 `Ironfang` 静态底盘上限（`§3.6`）。 |
| **Party A B1 + Codex §4** | `BLOCKER` | `policy.rs` `[u16; 8]` 与 `corporate_market.rs:144,199,249,297` 定长 8 行业数组破坏扩容与旧档兼容 | **Accepted & Fixed** | 将税率与行业缓存迁移为数据驱动 `BTreeMap<FirmSector, ...>` / 索引数组，提供旧 8 行业 JSON/SQLite 向后兼容反序列化，并复用 `p4_phase3_and_capex_per_polity_parallel_is_bit_exact_and_conserves_sfc` 验证并行双路径一致（`§2.1 / §3.1`）。 |
| **Party A B2 + Codex M1** | `BLOCKER` | 新行业开局狂吃超导/复材抽干船厂供应链，且高技工门槛与典籍教育互锁成“鸡生蛋”死锁 | **Accepted & Fixed** | 首期收敛为 **10 行业 × 13 商品**（独立新增 `MachineWorks` 与 `OrdnanceWorks`，`cultural_media` 挂在 `LightConsumer` 可切换产线，**`biomed_supplies` / `BiomedLabs` 作为 Phase 2.5 数据驱动生物/福利包平滑扩展**）；配方去超导解耦，保留口耳师徒基础教育与手工低效施工回退，企业技工按实际岗位池互斥分配（`§3.1`）。 |
| **Codex M2 + Party A M1** | `MAJOR` | 共享国内市场价格溢出污染跨星 DiD；早期 2–3 星小国无对照星；2 月试点无法证明 240 月文化；伪精确 15 年预警 | **Accepted & Fixed** | 采用三级自适应实证设计（小国/首都优先单星分区对照 `20% vs 80%` → 大国低溢出跨星对照 → 混杂时显式降级 `DescriptiveOnly`）；严格区分“短期履约/采用实测”与“附带条件的结构风险”；删除伪精度 15 年预测；新增离线同种子反事实回放仅作开发 QA 校验（`§3.4`）。 |
| **Codex M3** | `MAJOR` | `&SeatObservation` 尚未定义白名单，调安家金预览可二分反推隐藏接受阈值 | **Accepted & Fixed** | 明确定义 `SeatObservation` 字段白名单/精度/过期时间戳；预览对贵族接受度仅返回基于公开历史推断的**粗粒度区间**，真实答复仅在权威 `OfferCapitalCompact` 发生；强制双世界隐藏真值扰动逐字节一致单测（`§2.2`）。 |
| **Codex M4** | `MAJOR` | 核心-边缘合作仅在签约瞬间成立，缺周期性违约博弈与 `governor_rebate_bp` 付款方 | **Accepted & Fixed** | 周期性对比 `V_refuse / V_comply / V_defect`（含查处概率、没收损失、剩余任期）；明确 `governor_rebate_bp` 由 `AccountId::Polity` 按首都实收原料量支付给 `GovernorEstate`（100% SFC）；明确违约检测与继任规则（`§3.5`）。 |
| **Codex M5** | `MAJOR` | 思潮采用未定义具体行动规则；“嫁接直降 65% 张力”滑回硬编码 Buff 卡 | **Accepted & Fixed** | 砍掉抽像四维坐标与固定 `-65%` 嫁接 Buff；每项 `PracticeVersion` 必须声明 `eligibility / demand / payer / capacity / fulfillment / exit`，嫁接仅替换具体制度条款（如把脱产工资损失改由雇主夜校补贴），抵制下降由受损阶层现金流改善**自然涌现**（`§3.3`）。 |
| **Codex M6** | `MAJOR` | 季度战略 AI 与现有月度地方 AI 冲突；目标函数混量纲 | **Accepted & Fixed** | 建立唯一政策意图仲裁层：季度计划产出带版本 `StrategicDirective`，月度地方/国家 AI 消费并服从该约束；目标项全按公开基线归一化为 `bp`，保留 `StatusQuo` 与 `SurvivalFloor` 候选，切换成本仅扣一次（`§3.7`）。 |
| **Codex M7** | `MAJOR` | `Survey` 目标未互斥；试点引用可变假设；诊断卡按钮缺命令映射 | **Accepted & Fixed** | `SurveyTarget` 改为互斥枚举；试点绑定不可变 `PracticeVersionId + bundle_hash + baseline_snapshot`；补全全部按钮到精确 `SeatCommand` 与托管/退费账户映射（`§2.2`）。 |
| **Codex m1–m3 + Party A 裁剪** | `MINOR` | 路线四态不完整、日级到期尾延迟、版本去重、首发 256 项膨胀 | **Accepted & Fixed** | 明确 4 条飞升信号（`cosmopolitan_ark` 挂内部宪政/人才虹吸压力而非野生阵营）；日级用 `BTreeMap<u64, Vec<Id>>` 到期桶索引；按规范化条款哈希去重并保留 24 月归档窗口；架构支持每层 `>=64` 扩展，**MVP 首发精选 28–32 个高杠杆实践**（`§3.3 / §3.6`）。 |

> **保留的显式产品取舍（交由用户最终确认）**：
> - **关于 `BiomedLabs / biomed_supplies`（医药生科）**：Codex 从控制首期经济动荡与性能预算出发，建议首期采用 **10 行业 × 13 商品**（先落 `machinery`、`armaments`、`cultural_media`），把 `biomed_supplies` 作为 Phase 2.5 数据驱动包紧随其后补齐；Party A 认为如果希望首期就体验“外围血汗矿星靠镇痛医药硬压工伤疲劳 + 基因飞升前置土壤”，也可直接一步做到 **12 行业 × 14 商品**。本定稿将底层引擎设计为**完全数据驱动的开放商品/行业表**，默认以 **Phase 1 = 10 行业 × 13 商品（含机械、军械、资讯典籍）** 稳步验证经济闭环，并在 **Phase 2.5 无痛热插拔扩展 `BiomedLabs` 与独立 `MediaPress`**（若用户拍板首期就要全量，可零架构改动直接并入 Phase 1）。

---

## 2. 硬化后的系统架构与接口契约

### 2.1 三层解耦与零前端数学架构

```mermaid
flowchart TB
    subgraph L1["Layer 1: data/v2/ (纯整数 JSON · 零浮点)"]
        J1["economy/macro_and_sectors.json<br/>数据驱动商品/行业表(首期13品10业, Phase 2.5扩展医药/独立印务) · 7人类兵种去重军械BOM"]
        J2["society/practices_and_strata.json<br/>四层可扩展实践定义(MVP 28-32精选, 开放>=64/层) · 条款化嫁接规则 · 教育/传播参数"]
        J3["society/compact_and_ascension.json<br/>首都契约参数 · 飞升相变阈值 · 四大原生危机CrisisIntent反噬矩阵"]
    end

    subgraph L2["Layer 2: scripts/v2/ (确定性 Lua 5.4.7 · 0日级Lua)"]
        S1["society/ecology.lua<br/>本土萌芽s · 吸引力u · 抵制r* · 退出q · 阶层现金流冲突评估"]
        S2["society/academy.lua<br/>只读沙盒情景预演 · 三级实证归因 · 四色白话诊断卡"]
        S3["society/compact.lua<br/>V_refuse/V_comply/V_defect 整数LUT折现 · 违约检测与清算"]
        S4["society/strategy_ai.lua<br/>季度组合包求解 · StrategicDirective意图仲裁 · 双周期滞回"]
        S5["formulas/baked_society.lua<br/>启动一次性烘培进Rust LUT（严格 DailyLuaCalls == 0）"]
    end

    subgraph L3["Layer 3: crates/sc-core/src/v2/society/ (纯整数多核Rust + SFC)"]
        M1["strata.rs<br/>唯一move_persons() · 4阶层自然人守恒 · 教育瓶颈管道"]
        M2["ecology.rs<br/>单次i128除法+有符号余数防冻 · 互斥组容量守恒 · 商路传播"]
        M3["academy.rs<br/>Survey/Pilot到期桶索引 · 不可变PracticeVersion · SeatObservation白名单预览"]
        M4["equity_registry.rs<br/>唯一(FirmId,Generation)剩余权益表 · 统一patrimony+CapitalCompact分红清算"]
        M5["ascension_crisis.rs<br/>AscensionSignal + CrisisIntent -> crisis_budget & wild_director统一裁决"]
    end

    J1 & J2 & J3 --> S1 & S2 & S3 & S4 & S5
    S1 & S2 & S3 & S4 & S5 --> M1 & M2 & M3 & M4 & M5
    M1 & M2 & M3 & M4 & M5 <--> Existing["corporate_market / planetary / ground_warfare / policy / governance / rebellion_regime / wild_factions / crisis_budget"]
```

### 2.2 精确权威命令、观察白名单与一键操作映射
在 `crates/sc-core/src/v2/types.rs` 新增 `SeatCommand::Society(SocietyCommand)`（全量同步 `kind_name()`、`schema_catalog()`、`sc-cli` 与 `web/js/lord_society_ui.js`）：

```rust
pub enum SurveyTarget {
    DomesticPlanet(PlanetId),
    ForeignTradePartner(PolityId),
}

pub enum SocietyCommand {
    /// 派遣社会科学院调研（目标互斥；经费 Polity -> Households，按需买 cultural_media）
    Survey {
        target: SurveyTarget,
        focus_strata: Vec<CivilStratum>,
        budget_cr: i64,
    },
    /// 登记不可变实践版本（规范化条款去重，生成确定性 PracticeVersionId）
    RegisterPracticeVersion {
        base_practice_id: String,
        amendments: Vec<String>,
    },
    /// 启动试点实验（绑定不可变 version_id、当前 bundle_hash 与基线快照，期中不可篡改）
    StartPilot {
        version_id: String,
        treatment_planet_id: PlanetId,
        mode: PilotDesignMode, // WithinPlanetCohortSplit | CrossPlanetMatched(Option<PlanetId>) | SinglePlanetDescriptive
        budget_cr: i64,
        months: u8, // 2..=6
    },
    /// 中止试点（未花完托管预算原路退回 Polity）
    CancelPilot { pilot_id: String },
    /// 调整某实践或第 4 层政令的引导姿态与预算上限（亦用于压制高风险飞升试点）
    SetSteeringOrDecree {
        version_id: String,
        posture: SteerPosture, // Catalyze | Neutral | Suppress | EnactDecree | Suspend
        scope: PolicyScope,    // EmpireWide | CapitalCore | PeripheryFiefs | Planet(PlanetId)
        monthly_budget_cap_cr: i64,
    },
    /// 调整本国轻工产线配额倾向（用于响应诊断卡“采购/增产典籍”一键动作）
    SetCivicLineDirective {
        planet_id: PlanetId,
        cultural_media_share_bp: u16, // 0..=8000 bp，仅在直辖或签约星生效
    },
    /// 发起或修订首都核心-边缘契约（真实签发才触发贵族/总督实盘答复）
    OfferCapitalCompact {
        monopoly_sectors: Vec<FirmSector>,
        preferred_pool_cap_bp: u16, // 硬封顶 <= 4500 bp
        governor_rebate_bp: u16,    // 由 Polity 按首都实收原料量支付
        periphery_labor_attachment: bool,
        customs_ideology_quarantine: bool,
        invites: Vec<CompactInvite>, // sweetener_cr 分12月履约发放，续约不重复领
        expiry_months: u16,
    },
    /// 依法终止契约并清算未履约条款（严格遵循退款与 I4 资产保留检查）
    TerminateCapitalCompact { compact_id: String },
}
```

- **编译期 `vtruth` 隔离与 `SeatObservation` 白名单契约**：
  - 明确定义 `pub struct SeatObservation`（仅从 `SeatView` 同源公开数据源构造）：包含本国各星公开账本、已完工 `Survey` 报告（带日期/覆盖率/测量误差）、公开市场价格、已公开通商伙伴主流思潮、贵族/总督历史公开收支（**严格剔除** `Governor.greed_bp`、`death_month`、`UndergroundPact` 未侦破节点、隐藏物理真值与随机种子）。
  - `preview_society(obs: &SeatObservation, cmd: &SocietyCommand, horizon_months: u16) -> Result<SocietyPreview, CoreError>` 仅接收 `&SeatObservation`。对 `OfferCapitalCompact` 的预览只返回**基于公开历史的接受度粗区间**（严禁返回精确秘密保留价，防玩家靠调安家金二分套真值）。
  - **强制回归门禁**：双世界测试（公开 `SeatObservation` 逐字段一致，隐藏真值全部扰动）下，`preview_society()` 与 AI 产出的 `Vec<SeatCommand>` 必须**逐字节一致**！

### 2.3 对齐真实 `engine.rs` 的严格无环执行时序
- **每日 Tick（`DailyLuaCalls == 0`）**：`academy::step_day_expiry_buckets(world)` 按 `BTreeMap<u64, Vec<ItemId>>` 检查 `day` 桶（平日 `O(1)`，到期日 `O(k)`）触发调研/试点到期状态标记与关键帧提示。
- **月末宏观边界（精确锚定 `engine.rs:3570–3654`，标明 `t` 期与 `t+1` 期归属）**：
  1. **Before `planetary::settle_planetary_economy_month`（`t` 期输入冻结）**：
     - `society::freeze_monthly_policy_and_demand(world)`：锁定本月生效的 `t-1` 期思潮分布、第 4 层政令、试点特区参数与 `CapitalCompact` 禁建约束；生成本月 `t` 期消费篮子权重、教育招生意向、自动化机具采购意向与轻工印务产线配额。
  2. **Inside `planetary` & `corporate_market`（`t` 期市场出清与实物结算）**：
     - 全银河 13/14 商品注水出清结算产量、价格、运费、关税与工资；更新机械存量 `K_next = K + installed - retired` 与备件维修实物消耗；按唯一岗位池分配技工。
  3. **Inside `corporate_market::settle_post_tax_dividends_capex_and_ma`（`t` 期唯一权益分红）**：
     - 冻结本厂 `(FirmId, Generation)` 权益快照 → 结清 `Corp` 与母公司持股 → 调用 **`equity_registry::settle_residual_dividends`** 统一分配 `local_patrimony_bp`、`CapitalCompact` 优先池（总池 `<= 4500 bp` of `R`）与 `Households` 余额（100% SFC）。
  4. **Existing Mid-Month Settlements**：`policy::settle`（含军械治安消耗）→ `governance::settle_governance_month`（含 `Polity -> GovernorEstate` 原料上供返点）→ `patent_ecosystem`（直接读 `researcher_persons` 与企业研发实付，零叠加 Buff）→ `rebellion_regime`（`parliament_rebellion.lua` 读真实 `armaments` 武装率）→ `void_swarm` → `ground_warfare`（7 人类兵种原子军械招募/补员）→ `wild_factions`。
  5. **After ALL Ownership/Regime/War Mutations & Before `ai::plan_month_ai`（`t` 期事后演化 → 产出 `t+1` 状态）**：
     - `strata::settle_monthly_education(world)`（基于月初快照逐阶晋升，每人最多 1 级）；
     - `ecology::step_monthly_evolution_par(world)`（Rayon 并行读取只读快照，按排序键串行提交 `t+1` 期思潮渗透率/余数/抵制）；
     - `academy::evaluate_active_pilots_month(world)`（在所有权变动之后归因，若试点星易主/遭封锁自动中止或降级证据）；
     - `compact::evaluate_compliance_and_defections(world)`（评估 `V_refuse/V_comply/V_defect`、处理违约/没收/换届）；
     - `ascension_crisis::evaluate_signals_and_emit_intents(world)`（产出 `AscensionSignal` 与 `CrisisIntent` 写入统一危机导演队列，**下月由导演按半槽裁决**）。
  6. **Inside `ai::plan_month_ai`（季度意图仲裁 → 合并进 `monthly_cmds`）**：
     - 每季度末由 `society/strategy_ai.lua` 产出带版本 `StrategicDirective`，与现有国家/地方月度 AI 统一仲裁后合并为单一 `monthly_cmds` 提交。

---

## 3. 核心算法、数据结构与正确性不变量

### 3.1 数据驱动工业扩展（首期 `10 行业 × 13 商品`，Phase 2.5 无痛扩展至 `12 行业 × 14 商品`）

- **去超导解耦配方与鸡生蛋防死锁（首期 3 新商品 / 2 新行业）**：
  1. **`machinery`（工业机械）** ← 独立行业 `MachineWorks`：`alloys 5 + composites 2 + energy 4` → `6`（不抢稀缺 `superconductors`！）。
     - **防开局死锁**：普通扩产保留低效人工施工路径（无需 `machinery` 也可恢复产能）；`K_next = K + installed - retired`，维修耗机械备件与新增安装严格分账记实物守恒。
     - **产出上限**：$Q = \min(Q_{\text{site}},\, Q_{\text{inputs}},\, a \cdot L_{\text{raw}} + b \cdot \min(K,\, c \cdot L_{\text{skilled\_alloc}},\, E / e))$，其中 $L_{\text{skilled\_alloc}}$ 由本星统一劳动力出清按工资互斥分配，**严禁多家企业重复计入同一批技工**！
  2. **`armaments`（陆战军械与治安武装）** ← 独立行业 `OrdnanceWorks`：`alloys 4 + minerals 4 + energy 3` → `10`（不抢 `superconductors` 与 `armor_plate`！）。
     - **仅迁移 7 种人类可募兵种**（`is_human_recruitable == true`），从原 `batch_bom` 扣除已折入军械的基础合金，重装板材/超导/稀有气保留在精锐专属附加 BOM 中。
     - **修复现有招募硬漏洞**：废除 `ground_warfare.rs:2015–2049` 的 `avail.min(required)` 静默截断，改为原子 `RecruitmentQuote` 全量预检（库存 + 现金 + 预备役 + 容量全满足方扣除，装备采购与训练工资拆账）；跳帮复用已装备部队严禁双扣。
     - **接入叛乱武装支柱**：`parliament_rebellion.lua:359` 检查地方军械库存与装备率；缺械省份仍可罢工、破坏，但武装叛军战力大幅受限（真实物理削藩！）。
  3. **`cultural_media`（资讯典籍）** ← 首期由 `LightConsumer` 的**可切换产线**（`minerals 4 + energy 4` → `12`，与 `consumer_goods` 共享有限产能，**严禁免费联产**！）生产，且 `CapitalCompact` 可按契约限制签约外围星的典籍产线配额上限；开局保留低效口耳师徒教育路径保证零典籍也可缓慢起步。
  4. **Phase 2.5 数据驱动无缝扩展（零架构改动）**：待首期经济与 100 年船厂基线校准通过后，通过纯 JSON/Lua 扩展加入 `BiomedLabs -> biomed_supplies`（`food 6 + minerals 2 + energy 3 -> 10`，支撑血汗镇痛与基因飞升）以及按需将 `MediaPress` 拆为独立行业。
- **固定 8 行业代码彻底解除**：同步改造 `policy.rs::Plan`（支持旧 8 数组反序列化兼容）与 `corporate_market.rs:144,199,249,297` 缓存结构，并保留所有空供需商品 `O(1)` 早退优化。

### 3.2 四阶层自然人守恒与单入口 `move_persons()`
```rust
pub struct StratumVector {
    pub unskilled: i64,
    pub literate: i64,
    pub skilled: i64,
    pub researcher: i64,
}
// 全局硬不变量：每个 Planet / Cohort / Ship 旁表非负且 sum == 对应总自然人数
```
- **唯一人口搬移原语 `strata::move_persons(src, dst, count, selector)`**：统一接管 `military.rs:1096`、`ship_cohorts.rs:526`、`corporate_market.rs:7492–7495`、`policy.rs`、`ground_warfare.rs`、`rebellion_regime.rs` 全部人口流动。征兵/登舰/迁徙按批次携带真实 `StratumVector` 存入轻量旁表，复员/登陆原样归还，**彻底杜绝“送技工入伍、复员变农民或凭空造研究员”漏洞**。
- **月度教育管道（读月初快照，单人单月最多升 1 级）**：
  $$n_{k \to k+1} = \min\Big(\text{意愿申请}_k,\, \text{师资与学宫容量},\, \lfloor M_{\text{media}} / q_k \rfloor + n_{\text{oral\_base}},\, \lfloor B_{\text{edu}} / c_k \rfloor,\, \text{可脱产上限}\Big)$$

### 3.3 四层宽容量活体思想生态、单次 `i128` 余数算子与条款化嫁接
- **四层与天然惯性**：`L1 世界观/终极信仰 (τ=240月)`、`L2 文化与求知实践 (τ=60月)`、`L3 政治组织与意识形态 (τ=18月)`、`L4 领主治理政令 (τ=3月)`。
- **宽容量稀疏结构**：架构开放每层 `>= 64` 可扩展定义（MVP 首发精选 `28–32` 个高杠杆实践），每星维护稀疏 `BTreeMap<PracticeVersionId, AdoptionState>`，**无硬装备槽上限**；仅显式标注 `exclusive_group` 的互斥实践共享 `B = 10_000 bp` 容量。
- **零魔法条款契约（彻底消灭硬编码 Buff 卡）**：
  每个 `PracticeVersion` 在 JSON/Lua 中必须显式声明六要素：`{ eligibility, demand_basket, payer, capacity_source, fulfillment_rule, exit_trigger }`。
  - **嫁接（Amendment / Grafting）**只允许替换已声明的制度条款（如将脱产教育中的 `payer: worker_wage_loss` 改为 `employer_night_shift_stipend`，或把 `eligibility` 缩窄为 `capital_burghers_only`）；版本按规范化条款哈希去重，**绝不继承旧版本实验报告**。抵制率下降完全源于受损阶层在新条款下真实账本亏损缩小！
- **单次 `i128` 截断除法 + 有符号余数动力学（Rust 唯一确定性算子，消除 Lua `//` 与 Rust `/` 分歧）**：
  令 $B = 10\_000$，跨星传播输入 $D_{i,m}$ 由上月商流/舰城/行商归一化权重算得并乘以媒介可达与检疫系数；由 Lua 返回整数 `[0, B]` 区间内的 `(s, u, f, r_star, q)`，Rust 执行：
  1. **抵制更新**：`num_r = (r_star - r) * B + rem_r` → `dr = trunc_div_i128(num_r, B * tau_r)`，`rem_r' = num_r - dr * B * tau_r`，`r' = clip(r + dr, 0, B)`。
  2. **采用演化（单次除法零内层归零）**：
     - 令 `P_raw: i128 = max(s, D) * u * f * (B - r)`（尺度 $B^4$）；
     - 对独立实践：`num_x: i128 = (B - x) * P_raw - x * q * B^3 + rem_x`，分母 `DEN: i128 = B^4 * tau`；
     - `dx = trunc_div_i128(num_x, DEN)`，`rem_x' = num_x - dx * DEN`，`x' = clip(x + dx, 0, B)`。
  3. **互斥组容量守恒**：同组所有成员先统一结算退出 `x_mid = x - exit_delta`，算出组剩余自由容量 `free = B - sum(x_mid)`，若全部成员欲增总和 `sum(inflow) > free`，按整数比例 + 最大余数法（稳定 `version_id` 破同分）压缩流入，**保证 `sum(x') <= B` 恒成立**。
  4. **防误删休眠清理**：仅当 `x == 0 && spark == 0 && rem_x == 0 && budget == 0` 且连续休眠 `>= 6` 个月才从稀疏映射移除，绝不误杀缓慢渗透的深层 `L1` 思潮。

### 3.4 社会科学院三级实证试点与零心算四色诊断卡
- **绑定不可变快照**：`StartPilot` 锁定 `PracticeVersionId`、`bundle_hash`、`baseline_snapshot`、`metrics` 与污染阈值。
- **三级自适应实证设计**：
  1. `WithinPlanetCohortSplit`（首选于首都与 `< 4` 星小国）：在目标星划出 `20%` 试点特区/人群与同星其余 `80%` 同步对比，免疫星际涨价与小国缺对照星问题；
  2. `CrossPlanetMatched`（`>= 4` 星且大范围推广前）：匹配低商流溢出对照星跑 DiD；若共享国内市场引发显著价格溢出或战争占领，自动降级为 `DescriptiveOnly` 并标出混杂原因；
  3. `SinglePlanetDescriptive`：无有效对照时的显式描述性试运行。
- **严格区分短期实测 vs 条件性结构风险（删除伪精确 15 年数字）**：
  界面四色白话卡片明确分两区——① **短期实测/情景范围**（🟢 正向实测变化、🔴 受损抵制阶层与原因、🟠 实物/教材/容量瓶颈、⚪ 证据等级与混杂警告）；② **结构性条件风险**（例如：*“若外围矿星长期维持低薪且与启蒙国开放通商，将出现高渗透与罢工风险”*）+ 底部一一映射到真实 `SeatCommand` 的一键操作按钮。
- **离线开发校验基线**：提供仅用于测试套件的同种子反事实无干预回放校验器，绝不向玩家或 AI 暴露反事实真值。

### 3.5 唯一剩余权益登记与持续博弈的凡尔赛核心-边缘契约（`equity_registry.rs`）
- **单一权威权益表（消除 `patrimony.rs` 重复出售漏洞）**：
  每个 `(FirmId, Generation)` 维护唯一 `ResidualEquityBook`：
  - 除去 `player_corp_bp + parent_firm_bp` 后的可分配剩余池恒满足：`local_patrimony_bp + sum(compact_claims.residual_bp) + household_residual_bp == 10_000`。
  - 优先分红总池硬上限 `sum(priority_cap_bp) <= 4_500 bp`（即最多分配剩余可分配净利 $R$ 的 45%；多人超额按认购比例整数分摊；亏损月零保底、零欠息累积）。
  - 股权受让款由 `NobleHouse` / `GovernorEstate` 支付至 `Households(PolityId)`，严禁计为企业现金；`governor_rebate_bp` 由 `AccountId::Polity` 按首都实收原料量支付给当任总督账户。
- **持续动态博弈（非签约即永久锁死）**：
  - 签约贵族绑定世袭家族，总督绑定 `ProvincialSeat(planet_id)`，安家金 `sweetener_cr` 分 12 期随月履约发放（同一受益人续约不得重复领）。
  - 贵族与总督周期性在 `compact.lua` 独立复评三选项净现值：`V_refuse`（拒绝签约）、`V_comply`（继续履约拿首都分红+低薪红利）、`V_defect`（暗中建地方军工/走私/转向叛乱，扣除查处概率 × 首都股权没收损失）。
  - **严格 I4 清算**：违约/叛乱没收份额回归可配售池；契约到期、企业重组或转制 `ParliamentaryRepublic` 时逐项清算权益，**仅清理已无任何持仓与余额的空壳账户，绝不误关仍有他项资产的家族账户**。

### 3.6 飞升相变信号 × 四大原生危机统一导演仲裁（`ascension_crisis.rs`）
- **4 条完整定义的飞升预留轨道**：`silicon_forge`（硅基合成）、`bio_evolution`（基因淬炼）、`noosphere_resonance`（星海灵觉）、`cosmopolitan_ark`（星城启蒙，对应内部高识字宪政与首都虹吸张力而非异星阵营），均采用**多条件持续达标 + 滞回退出**，本期仅产出 `AscensionSignal` 与 `PhaseTransitionHook::Eligible`。
- **统一 `CrisisIntent` 导演裁决机制（严格受控于 `crisis_budget.rs`）**：
  - 飞升路线失控反噬（`blowback_pressure_bp` 超阈值）**绝不直接刷舰队或建据点**，只向 `wild_director.lua` + `crisis_budget.rs` 提交 `CrisisIntent { faction_kind, source_polity, pressure_bp, target_system }`：
    - `silicon_forge` 反噬 → `SilicantConcord`（硅枢铸炉修会）
    - `bio_evolution` 反噬 → `IronfangHolds`（铁牙孢子战帮；首期接入因果触发与孢子远征，高阶内斗分级生态留待 Phase 3 后独立验证）
    - `noosphere_resonance` 反噬 → `StarweaveCourt`（织星古舟遗裔，**死守 `STARWEAVE_TOTAL_SOULS == 18_000` 零增发**，仅优先集结远距离预言打击）+ 高撕裂星系触发 `InversewakeCovenant`（裂隙熵蚀战团）
  - **导演合并与全状态机覆盖**：按野生阵营合并多国压力，执行单阵营战力/据点/冷却硬封顶；提交时重检 `crisis_budget` 半槽（虫潮预留/高潮期仅允许在肇事国本土占 `1 half-slot` 爆发局部危机，空槽期方允许 `2 half-slot` 升格星系大威胁）；明确定义阵营在 `Unawakened`（提前唤醒）、`Active`（定向增压引导目标）、`Purged`（满足冷却后重燃复辟）与 `Dormant` 四种状态下的合法转移，严禁生成第二套野生阵营实体。

### 3.7 7 国季度组合包 AI 与单一意图仲裁
- 每季度由 `society/strategy_ai.lua` 基于纯 `SeatObservation` 生成 `<= 8` 套完整组合包（含 `StatusQuo` 与 `SurvivalFloor`），经硬约束筛查后用公开基线归一化 `bp` 目标函数评估，连续两季度胜出且覆盖一次性切换成本方产出新版本 `StrategicDirective`（战时断供应急例外）。
- 既有月度国家/地方 AI 读取并服从 `StrategicDirective`（例如首都垄断期间地方 AI 不再同月违背契约自建外围军工），统一经 `monthly_cmds` 仲裁提交。议会转制严格走既有 `rebellion_regime.rs` 合法请愿与革命路径，严禁按 `empire_id` 写死剧本。

### 3.8 解构式「皇家商议厅」宪章架构、零弹窗独裁机制、宗座厅与桂冠殿（经 Codex `gpt-6.3-astra` 快速会诊硬化）

对标公司席位“无硬编码船种、由积木模块涌现能力”的哲学，领主政治架构彻底废除写死枚举，拆分为 **`CouncilCharter`（静态宪章）+ `CouncilRuntime`（动态履职队列与遥测）+ `ParliamentState`（议事容器）**，政体名仅作动态派生展示，全部经济/军事/叛乱门禁直接查询具体权力归属：

1. **皇家商议厅正交解构模型（自由组装涌现独裁 / 内阁 / 三级会议 / 两院立宪 / 共和 / 赛博威权）**：
   - `ExecutiveSource`：`Crown | Cabinet | Assembly`
   - `MinisterSeat[]`（逐席独立配置）：`Court`（亲信）/ `Hereditary`（世袭贵族）/ `Merit`（技术流官）/ `Majority`（多数派责任内阁）/ `Machine`（机械飞升算法副脑，需首都真实超导/机械/电力开机，断供即停发新任务）
   - `ChamberSpec[]`（0、1 或多院数组，每院独立配置贵族/等级/公民/产业法团代表及席位算法；空数组 = 无议会）
   - `SpeakerRole`：`Crown | Procedural | Chancellor`（君主兼任 / 程序议长 / 强权首辅）
   - `AuthorityRule[Domain]`：对 `DomainMask: u32`（民生、税收、预算、战争、和平、任免、弹劾、修宪等独立位）分别指定 `propose / approve / execute / veto / override` 权力主体与两院会签/限时否决规则
   - **编译期合法性门禁 & 旧宪章修宪规则**：拒绝无议院却设多数派内阁、拒绝不存在的审批主体或无出口死循环；修改 `CouncilCharter` **必须按旧宪章表决**，按新旧权限差精确计算失权集团，结合 L3 思潮与家族立场触发阻挠、逼宫或 `UndergroundPact`（强行改宪可行，但必扛真实政治冲突）。
   - **兼容 `rebellion_regime.rs`**：既有 `RegimeKind::{FeudalEmpire, ParliamentaryRepublic}` 仅保留作旧档迁移器（自动展开为两份等价 `CouncilCharter`），用统一宪章权限路由替换 `enforce_parliament_command_gate` 的硬编码共和判断，完整保留 `1A` 废藩与玩家留任闭环。

2. **零弹窗、零硬编码百分比的「纯独裁痛点」与飞升破局**：
   - **权责守恒的并行国务通道（严防空壳内阁刷并发）**：肉身独裁拥有 `2` 条主动国务并发通道；每名**独立活人**大臣仅在其拥有**真实领域裁量权**时多开 `+1` 专职通道（同一人兼任多席共享同一带宽；逐件须御批事项仍占君主通道）；议院对授权日常民生事务按委员会批量自动表决，**限时否决逾期自动生效（零弹窗阻断！）**，仅高危法案（砍军费、废首都契约、宣战、高税改）上浮关键决策卡。
   - **行政事实透明 vs 秘密结社分离（保护 `detected_by_lord`）**：纯独裁下远方星球政治/经济遥测按确定性 `(observed_day, source, reported_value)` 滞后粉饰（绝不篡改国库/市场硬账本，UI 显式标明滞后月数，零渲染随机数，玩家与 AI 同源）；议会实时公开**受监察的行政/经济事实**（缺货、贪腐、怨气、公开思潮），但**地下秘密结社仍须侦获**；内阁帮查但偏袒同盟家族。
   - **防“等待模拟器”的风险看板与常设应急预案**：地方缺货按 `(planet, commodity)` 合并为持续案件呈现在单一风险看板；内阁/议会在授权预算内自动微调稳价，纯独裁默认地方躺平，但允许独裁者**预先设定有限条「常设应急预案」并拖动队列优先级**，保证零弹窗高掌控感。
   - **飞升破局**：机械飞升通过真实消耗超导/机械/电力的中枢神经副脑扩容皇帝并发通道、直读传感器穿透官僚粉饰并启用算法自动微调；灵能活神穿透官僚粉饰并提供可验证神迹稳定未来信仰（但**不能抹除既有战败/饥荒历史损失**）。

3. **动态解锁殿堂 UI（宗座厅 × 桂冠殿）与《大独裁者》全衔自封**：
   - **轻量有界人物池**：优先复用既有 `NobleHouse` 与 `Governor`，新增按星球限额的轻量 `NotableCharacter`（每国活跃人数硬上限 `<= 12`，仅引用既有来源地/家族身份，离任压缩归档，严禁复制自然人或新开外部账户）。
   - **宗座厅（L1 组织化宗教解锁）**：独立教宗自带独立跨星宣教与慈善网但可绝罚谴责君主；领主亦可政教合一或自封「活体真神」（零神权掣肘，但战败/饥荒直接转化为 L1 伪神幻灭大叛乱）。
   - **桂冠殿（L2 人文英才风尚解锁）**：任命大哲学家（减学院盲区与促嫁接）、大文学家（引爆 `cultural_media` 加速思潮传播）、大科学家（拉动 `researcher` 与公司/部件商研发）、大艺术家（拉高首都 `luxury_goods` 与凡尔赛魅力）。
   - **【朕亲自兼任】全衔自封玩法**：任何宗座与桂冠皆可自封，自动把浮夸全称同步至外交界面与联机 `Seat::Corp` 军购公文抬头；**一人多衔共享履职时间，不凭空产生领域科研/创作加成**；在低识字神权社会触发贵族实付 `NobleHouse -> Households/Polity` 抢购御作与个人崇拜剧场，在高识字启蒙社会则触发落选天才经由 `strata::move_persons()` 真实外流敌国（Brain Drain）与地下讽刺出版物反制，直至极端飞升逆转。

---

## 4. 首个垂直可玩闭环与分阶段落地路线（MVP-First）

**锚定首个端到端垂直可玩闭环（富矿边星闭环）**：
玩家发现首都机械厂缺技工 → 社会科学院调研 → 试点「矿区夜校」并看到教材不足与矿主抵制的四色诊断卡 → 调配轻工印务产线并嫁接为「雇主赞助夜校」 → 在富矿星引入 `machinery` 自动化并配套「首都机械企业优先分红契约」收编封臣 → 战时航道被敌截断，迫使领主在“放开外围军械/工业自主”与“保住首都集权”间做出真正残酷的抉择。

| 阶段 | 核心交付内容 | 强制可量化退出门禁 |
|---|---|---|
| **Phase 0 · 底座与兼容迁移** | `SeatObservation` 白名单、`strata::move_persons()` 旁表、`equity_registry.rs` 统一权益表、`CouncilCharter` 宪章结构与旧 `RegimeKind` 迁移器、`policy.rs` & `corporate_market.rs` 解除固定 8 行业限制、`SeatCommand::Society` 与 `diff_seat_views` 骨架 | ① 关闭新功能时旧 389 项测试 100% 绿灯、旧 SQLite 存档与 `1A` 共和回放无缝迁移；② 双世界隐藏真值扰动测试逐字节一致；③ `p4_phase3_and_capex_per_polity_parallel` 1T == 6T 比特一致；④ JSON & Lua 热重载覆盖证明单测全过。 |
| **Phase 1 · 工业扩展、教育/军械闭环与权力队列** | `MachineWorks (machinery)`、`OrdnanceWorks (armaments)`、`LightConsumer` 可切换 `cultural_media` 产线、7 人类兵种原子 `RecruitmentQuote`、机械存量 `K` 与应急手工施工、四阶层教育管道；接入 `CouncilRuntime` 权力路由、并发通道队列、遥测滞后与地方应急预案 | ① 20 个配对种子跑前 20 年，验证首舰交付、造船量、缺货月数与实际工资无崩盘；② 零机械库存可自然恢复生产，军械/机械实物守恒差额 `== 0`，缺械招募原子拒绝零写入；③ 验证空壳内阁不增容、一人兼多席不增容、撤权不越权、无弹窗自动运行；④ `parliament_rebellion.lua` 军械武装联动生效。 |
| **Phase 2 · 四层活体生态、社会科学院、首都契约、人物殿堂与 UI** | `ecology.rs` 单次 `i128` 余数算子、28–32 个 MVP 精选实践、三级试点实验与四色诊断卡、`CapitalCompact` 持续违约博弈、L3 旧宪章修宪反制、有界 `NotableCharacter` 池 + 宗座厅/桂冠殿与《大独裁者》全衔自封、`web/js/lord_society_ui.js`（`morphHtml`）与 `sc-cli` 同源同步 | ① 64 定义/层压力测试 + 负余数跨 Lua/Rust 边界测试 + 互斥组容量守恒测试；② 正向/反噬/阻塞/证据不足四类诊断卡全可解释；③ 契约超售/短任期套利/叛乱没收/共和转制/企业重组 SFC `0 mCr` 守恒；④ 对照真实任命与全衔自封，验证人才迁移、绝罚、购画与讽刺出版均有真实事件与账目；⑤ 同房 `sc-cli` 与浏览器零刷新同步。 |
| **Phase 2.5 · 生物/福利扩展包（数据驱动验证）** | 按需通过 JSON/Lua 扩展接入 `BiomedLabs (biomed_supplies)` 与独立 `MediaPress`（验证零 Rust 结构返工） | 血汗矿星镇痛劳保、生育率与基因飞升前置土壤运行正常，全仓单测与 SFC 守恒全绿。 |
| **Phase 3 · 7 国演化 AI、飞升机械/灵能联动与危机导演百年压测** | `strategy_ai.lua` 季度仲裁、`ascension_crisis.rs` `CrisisIntent` 对接 `wild_director.lua` 与 `crisis_budget.rs`、机械超算供给/灵能神迹接入 `CouncilRuntime`、显式固定虫潮年份 (`swarm_year = 45`) 的长程基准回归 | ① 30 种子中 `>= 24` 局自然涌现 `>= 3` 类差异化社会与政治架构（含凡尔赛集权、高识字立宪与独裁流派）；② 四大阵营强制/同时/自然触发全部守住 `STARWEAVE_TOTAL_SOULS == 18_000` 与半槽预算；③ 同机同配置 `RAYON_NUM_THREADS=6` 100 年墙钟 `< 189.7s`（普通日 P95 `<= 3.52ms`、月结 P50 `<= 90ms`、`sys/real < 0.20`），400 年人物池有界、`0 mCr` / `0 persons` 漂移、`DailyLuaCalls == 0`，末百年相对第二百年耗时增幅 `<= 10%`。 |
