# Party A 盲写初稿：领主社会科学、四层活体主体思想生态、封建核心-边缘秩序与工业品扩展架构

> **Stage 1 Blind First-Principles Draft (Party A / Host)** — 严格独立撰写于阅读 Codex 初稿之前。

---

## 1. 核心论点与边界裁剪

### 1.1 最锋利的三个架构洞见
1. **将“社会主体思想”建模为行星级「活体四层生态场（Living 4-Layer Meme Field）」，而非国家全局 Buff 槽**：
   - 任何思想/文化/制度模块（`MemeId`）在代码里**绝不携带写死的 `+15% 科研 / -10% 稳定` 词条**，而是携带一组纯整数**行为偏置向量**（改变居民消费篮子权重、储蓄资本化率、识字技工转化阈值、购买力落差敏感度、各阶层议政诉求与思潮排斥矩阵）。
   - 第 1–3 层（信仰/世界观、文化/风尚、政治意识形态）采用**宽容量、由下而上自然涌现**的机制：每颗星球依据自身真实的工业品密度、贫富工资差、战争创伤、教育与商贸接触，按月自然萌芽、壮大或衰退多种并存思潮；领主只直接掌控第 4 层（治理与引导政令），通过**改变物质土壤、社会科学院调研/试点/打补丁、补贴催化或政令压制**来充当“园丁与舵手”。
   - 宽容量数据结构（每层支持多思潮并存 + `ascension_vector` 亲和累积）天然为未来「硅基合成 / 基因淬炼 / 心智共鸣 / 星城启蒙」等极端飞升路线提供**相变临界触发接口**，无需日后推倒重来。
2. **明确裁决：必须同时加入「工业机械（`machinery`）」与「陆战军械（`armaments`）」，外加「资讯典籍（`cultural_media`）」与「医药生科（`biomed_supplies`）」——精准扩充至 `12 行业 × 14 商品`**：
   - **为什么必加 `machinery`（工业机械与自动化机具）？** 它把“重工扩产 CapEx 资本品”与“少人富矿星自动化替人”合二为一：既让首都精密工业获得面向外围与外国的高毛利资本品出口引擎，又是少人富矿星爆发产能、民间自然涌现**义体/机械思潮（硅基飞升土壤）**及稠密星球触发“反机器骚乱”的唯一物理媒介。
   - **为什么必加 `armaments`（陆战军械与治安武装）？** 它把“陆军 21 兵种/跳帮轻重武备 + 内部治安镇压耗材 + 叛军武装瓶颈 + 军火出口代理战争”完全打通，同时严格与特许造船巨企（`Corp`）的星舰龙骨/巨炮隔离开（避免打乱现有 `locked_supply.rs` 与 7 车间 JIT 锁料链）！更重要的是，它赋予了封建首都集权最致命的物理锁链——**只要首都垄断 `armaments` 兵工厂，外围血汗矿星就算有 5 亿愤怒矿工，在弄不到走私军械前也只能赤手空拳挨打**。
   - **为什么辅以 `cultural_media` 与 `biomed_supplies`？** `cultural_media` 是识字技工转化、启蒙/宗教传播与跨国和平演变倾销的物理介质；`biomed_supplies` 是血汗矿区镇痛劳保、高战损陆军/禁卫恢复、福利生育率与**基因飞升土壤**的物理介质。
3. **凡尔赛首都集权（核心-边缘阳谋）必须是纯经济自利 NPV 驱动的 SFC 闭环，零硬编码好感**：
   - 扩展现有 [patrimony.rs](file:///Users/haoli/leehow/code2/star/crates/sc-core/src/v2/patrimony.rs) 与 [exchange.rs](file:///Users/haoli/leehow/code2/star/crates/sc-core/src/v2/exchange.rs)，设立**「皇家首都特许辛迪加优先分红池（`CapitalSyndicatePool`）」**：首都指定高附加值垄断行业（高科、奢侈品、机械、军械、印务）向签约放弃本地高阶建厂牌照的封臣贵族与达标总督分配**无投票权优先分红股（`preferred_bp`）**。
   - 贵族/总督 AI 严格比较 `NPV(签约拿首都分红 + 封地压低工价扩大矿山毛利)` vs `NPV(自己在封地硬建高科厂抬高本地工资)`：前者更赚钱时贵族**自愿签约、主动封杀封地启蒙读物以防矿工涨薪**，同时其资产一半“人质化”在首都账户中（叛乱即冻结破产）、封地失去高科与军械工业链（物理级削藩）。

### 1.2 明确拒绝做什么（严格边界裁剪）
- **拒绝超过 14 种商品 / 12 个行业**：不拆分“轻武器/重炮/弹药”或“农机/矿机/机床”，防止市场深度碎片化与月结注水出清耗时翻倍。
- **拒绝改动 `Corp` 星舰制造 BOM 引入 `armaments`/`machinery`**：星舰制造继续走 `alloys / armor_plate / composites / superconductors / rare_gas`，仅让 `Corp` 受益于首都高识字技工池、便宜原料与民间部件商气候，避免破坏已验证的百年船厂平衡。
- **拒绝逐人 Agent 仿真与日级 Lua 跨界**：人口技能分层与思潮传播全部为**行星级聚合纯整数状态**并在月结批处理；日级 tick 仅做 `O(1)` 实验/调研倒计时，死守 `DailyLuaCalls == 0`。
- **拒绝向人类玩家暴露 30 个微调滑块**：底层算账全由 Rust/Lua 预览完成，玩家只操作 4 个高语义动词（`调研 / 立项假设与试点 / 催化或嫁接打补丁 / 挂卸第4层政令`），并看到白话三栏因果诊断卡。

---

## 2. 整体架构与模块契约

### 2.1 三层解耦与模块拓扑

```mermaid
flowchart TB
    subgraph L1["Layer 1: data/v2/ (纯整数 JSON)"]
        D1["economy/macro_and_sectors.json<br/>14商品 · 12行业配方 · CapEx/陆军BOM"]
        D2["social/memes_catalog.json<br/>四层思潮/政令行为规则 · 土壤触发器 · 飞升亲和向量"]
        D3["social/academy_and_syndicate.json<br/>调研/试点费用 · 嫁接补丁 · 凡尔赛辛迪加参数"]
    end

    subgraph L2["Layer 2: scripts/v2/ (确定性 Lua 5.4.7)"]
        S1["social/meme_evolution.lua<br/>行星土壤萌芽 · 阶层抵制 · 层间张力 · 嫁接补丁求值"]
        S2["social/pilot_and_preview.lua<br/>假设预判 · 试点实测归因 · 人类白话诊断卡生成"]
        S3["social/capital_syndicate.lua<br/>贵族/总督 NPV 自利博弈 · 剪刀差与优股分红分配"]
        S4["ai/social_evolution_ai.lua<br/>7国地理禀赋诊断 · 试点试错筛选 · 制度自洽对齐"]
    end

    subgraph L3["Layer 3: crates/sc-core/src/v2/ (多核纯整数 Rust + SFC)"]
        R1["social_ideology.rs<br/>PolitySocialState · 四层生态 · 商路传播 · 飞升钩子"]
        R2["social_academy.rs<br/>调研/假设/试点实验日倒计时与月结实测对比"]
        R3["capital_syndicate.rs<br/>首都特许专营 · 优先股分红(SFC) · 叛乱冻结没收"]
        R4["corporate_market.rs / planetary.rs / ground_warfare.rs / policy.rs<br/>12行业注水出清 · 技能人口分层 · 军械陆战与镇压 · 消费篮子"]
    end

    D1 & D2 & D3 --> S1 & S2 & S3 & S4
    S1 & S2 & S3 & S4 --> R1 & R2 & R3
    R1 & R2 & R3 <--> R4
```

### 2.2 精确 `SeatCommand`、`SeatView` 与预览接口契约
新增 7 条领主专属权威命令（全部录入 `SeatCommand` + `schema_catalog()`，Web UI 与 `sc-cli` 同源）：
1. `LaunchSocialSurvey { target_planet_id: Option<PlanetId>, target_foreign_polity_id: Option<PolityId>, focus_stratum: SocialStratumFocus }` — 派遣社会科学院田野调研（15–30 日，经费 `Polity -> Households`）。
2. `StartSocialPilot { meme_id: String, target_planet_id: PlanetId, patch_variant: Option<String>, funding_cr: i64 }` — 在单星开启 2–3 月社会试点实验（含可选改良/嫁接补丁）。
3. `ResolveSocialPilot { pilot_id: String, action: PilotResolution }` (`AdoptSteer` / `ApplyGraftPatch` / `Archive`) — 实验结束后采纳催化、打补丁复测或封存。
4. `SetSocialSteering { meme_id: String, posture: MemeSteerPosture, scope: PolicyScope }` (`Catalyze` 补贴催化 / `Neutral` / `Suppress` 压制检疫 / `GraftTo { target_meme_id }`，范围支持 `EmpireWide` / `CapitalCore` / `PeripheryFiefs`)。
5. `ConfigureInstitutionalDecree { slot_idx: u8, decree_id: Option<String>, scope: PolicyScope }` — 装卸第 4 层领主直接掌控的治理与经济政令。
6. `ConfigureCapitalSyndicate { enabled: bool, monopoly_sectors: Vec<FirmSector>, noble_preferred_pool_bp: u16, governor_rebate_bp: u16, periphery_labor_attachment: bool, customs_ideology_quarantine: bool }` — 调整凡尔赛首都特许辛迪加宪章与分红比例（仅封建制或特定集权意识形态可用）。
7. `InviteNobleToSyndicate { house_id: HouseId, sweetener_grant_cr: i64 }` — 定向统战单家大贵族（带可选一次性签约安家金），逐个击破或全员签发。

**只读预览端点（零前端数学）**：
- `POST /api/v2/social.preview`（及 `sc-cli social-preview`）：输入拟试点模块/补丁或拟修改的 `CapitalSyndicate` 参数，返回纯中文白话**三栏诊断卡**：`immediate_gains_zh`、`tradeoffs_and_resistors_zh`（精确列出哪家贵族算账赞成/反对、缺哪种商品导致传不出去）、`structural_warnings_zh`（10–20 年远期隐患预警）、`layer_tension_links`、`ascension_deltas`。

### 2.3 主循环插入时序（`engine.rs`）
- **每日 Tick（严格 0 Lua）**：仅调用 `social_academy::step_social_academy_day`（推进调研与试点倒计时、触发关键帧通知，耗时 `< 15 µs`）。
- **月末宏观边界（`day % 30 == 0`）**：
  1. 在 `planetary::settle_planetary_economy_month` **之前**：`social_ideology::prepare_monthly_behavioral_hooks`（把各星当前四层思潮生态与第 4 层政令编译为当月只读行为参数快照：消费篮子权重、机械替人系数、技工转化率、薪资底线压制、首都特许限制）。
  2. 在 `corporate_market::settle_post_tax_dividends_capex_and_ma` **内部**：插入 `capital_syndicate::settle_preferred_dividends`（优先从首都特许企业税后净利向签约贵族/总督发放优先股分红，再分配剩余股东分红，严格 I1–I4 守恒）。
  3. 在 `policy::settle` 与 `governance::settle_governance_month` **之后**：`social_ideology::step_monthly_meme_emergence_and_diffusion`（按本月真实工资/缺货/战损/贸易量并行计算各星思潮自然萌芽、跨星商路扩散、阶层抵制与 `AscensionSignal` 累积）→ `social_academy::evaluate_active_pilots_month`（对比试点星实测 vs 基线，写入实证报告）。
  4. 在 `ai::plan_month_ai` **内部（Rayon 并行）**：运行 7 国社会演化 AI 与制度协同对齐求解器。

---

## 3. 核心算法、数据结构与正确性不变量

### 3.1 `12 行业 × 14 商品` 完整配方与社会耦合表

| 新增行业 (`FirmSector`) | 产出商品 (`resource_id`) | 每 scale 原料投入 | 所需技能占比 (`skilled_req_bp`) | 核心需求池与社会逻辑角色 |
|---|---|---|---|---|
| `MachineryWorks` *(精密机械厂)* | `machinery` *(工业机械)* | `alloys 5 + superconductors 2 + energy 4` | `5500 bp` (55%) | ① 所有行业扩产/维护 `CapEx` 刚需资本品；② 自动化生产替代低端劳工（少人富矿星起飞）；③ 触发民间义体/机械思潮（硅基飞升土壤） |
| `OrdnanceWorks` *(军械兵工厂)* | `armaments` *(陆战军械)* | `alloys 6 + armor_plate 2 + energy 4` | `4000 bp` (40%) | ① 21 兵种陆军/跳帮招募与月度战损补给 BOM；② `policy.security` 治安镇压物理耗材；③ 叛乱军武装门槛（缺军械战斗力折损 `-55%`）；④ 军火出口与军国主义内需引擎 |
| `BiomedLabs` *(医药生科厂)* | `biomed_supplies` *(医药生科)* | `food 6 + rare_gas 3 + energy 4` | `5000 bp` (50%) | ① 血汗矿星劳保镇痛（压制工伤疲劳与骚乱）；② 陆军/禁卫战损减员恢复与生育率提升；③ `GenePaladin` 与基因优化思潮（生物飞升土壤） |
| `MediaPress` *(资讯印务署)* | `cultural_media` *(资讯典籍)* | `composites 3 + energy 4 + minerals 3` | `6000 bp` (60%) | ① 普通劳工→识字技工转化燃料；② 思潮跨星扩散速度与启蒙/神权教化载体；③ 跨国倾销和平演变武器；④ 心智共鸣/灵能与启蒙土壤 |

*注*：现有 8 行业的 `capex_materials_per_100cr` 统一加入 `machinery`（1–2 单位）替代部分裸矿/合金，确保机械产业在全银河和平与战时均有刚性基础盘；`ground_warfare.rs` 的 21 兵种 `batch_bom` 接入 `armaments`（高阶兵种如 `GenePaladin` 同时耗 `armaments` + `biomed_supplies`，机甲/炮兵耗 `armaments` + `machinery`）。

### 3.2 行星人口技能分层守恒（Zero `OriginCohort` Drift）
不改动 `PlanetPopPool` 自然人总量守恒结构，在 `PlanetDevelopment` 新增纯整数结构字段：
```rust
pub struct PlanetSocialProfile {
    /// 民事人口中具备识字/工程技能的比例 (`500..=9500 bp`)；非独立人头池，避免破坏 OriginCohort 守恒！
    pub skilled_share_bp: u16,
    /// 社会分层结构 (`laborer_bp + burgher_bp + elite_bp == 10_000`)
    pub laborer_bp: u16,
    pub burgher_bp: u16,
    pub elite_bp: u16,
    /// 本星活跃思潮渗透率 (`meme_id -> adoption_bp in 0..=10_000`)，按 prune floor >= 200 bp 有界裁剪
    pub meme_shares_bp: BTreeMap<String, u16>,
    /// 本星正在萌芽的民间思潮火花 (`meme_id -> spark_bp in 0..=1000`)
    pub emerging_sparks_bp: BTreeMap<String, u16>,
    /// 本星当前思想抵制热力（按阶层归因）
    pub resistance_log: Vec<StratumResistanceNote>,
}
```
- **技工匹配方程**：每颗星球可用技工 `L_skilled = civilian_labor_units * skilled_share_bp / 10_000`。若某高阶行业（如 `HiTech` 需 `60%` 技工）所在星球技工不足，企业产出乘以软封底短缺因子 `staff_eff_bp = clamp(avail / req, 4500, 10000)`，同时拉高技工薪资溢价！
- **自动化替人方程**：企业购入 `machinery` 作为生产投入时，有效低端劳力 `L_eff = L_raw * (10_000 + auto_bonus_bp) / 10_000`，其中 `auto_bonus_bp` 封顶 `8_000 bp`（+80%），由星球当前机械思潮渗透率与 `machinery` 满足率共同决定。

### 3.3 四层宽容量活体思潮生态与传播动力学
- **容量设计（支持后期极端飞升，同时防 400 年无限膨胀）**：
  - `L1 OntologyFaith`：软上限 `8` 个并存思潮（国家主流认定门槛 `>= 1500 bp` 人口加权占比，但次生极端思想只要 `>= 200 bp` 即保留在生态中可被催化）；
  - `L2 CultureEpistemology`：软上限 `16` 个并存文化特征（绝大多数自发萌芽）；
  - `L3 PoliticalIdeology`：软上限 `10` 个并存政治流派；
  - `L4 InstitutionalDecree`：领主直接掌控槽位 `cap = (3 + admin_spire_sum/2 + academy_lv).clamp(3, 12)`，每槽可指定 `EmpireWide | CapitalCore | PeripheryFiefs`。
- **单月思潮演化方程（纯整数 `i128` 运算，Lua `social/meme_evolution.lua` 执行）**：
  对星球 $p$ 上每个候选思潮 $m$：
  $$\Delta S_{p,m} = \underbrace{\text{SoilDrive}(p, m)}_{\text{物质/产业/工资/战损土壤}} + \underbrace{\text{Diffusion}(p, m)}_{\text{贸易流+舰城+行商传播}} + \underbrace{\text{LordSteer}(p, m)}_{\text{补贴催化/政令抑制}} - \underbrace{\text{ClassResist}(p, m)}_{\text{受损阶层/贵族封杀}} - \underbrace{\text{LayerFriction}(p, m)}_{\text{上下层逻辑冲突}}$$
  - **传播通量 `Diffusion(p, m)`**：按星图邻接或真实 `DomesticFill` / `TradePact` / `Voyager` / `SpaceCity` 月度往来权重加权求和，并乘以本星 `cultural_media` 可负担率 `media_afford_bp`（若买不起典籍且非纯口耳相传的原始教派，传播衰减 `-70%`！）以及海关检疫系数（开启检疫则跨国传播 `-75%`，但同步扣除关税/贸易效率）。
  - **层间张力 `LayerFriction`（防无脑混搭与催生历史变革）**：每个模块在 JSON 中声明 4 维正交哲学坐标（如 `authority_axis: -100..+100`, `epistemic_axis`, `material_axis`, `somatic_axis`），跨层高占比思潮的轴向距离超阈值即自动产生**层间撕裂度（`layer_tension_bp`）**——不仅在 UI 上画红线预警，还会真实推高 `policy.rs` 的政治激进化与议会/变法压力！
  - **嫁接补丁机制（`GraftPatch`）**：试点实验完成后，领主可将冲突思潮 $m$ 与底层已有主流思潮 $b$ 进行神学/理论嫁接（在 `PolitySocialState.grafted_patches` 记录 `(m, b)`），将两者之间的 `LayerFriction` 降低 `65%`，代价是 $m$ 的极端驱动效力封顶打折 `25%`（历史上的“中体西用 / 皇家开明专制”）。

### 3.4 凡尔赛首都辛迪加 SFC 闭环账本算法
- **专营特许（`CapitalSyndicateConfig`）**：首都可指定 `1..=4` 个高阶行业（`HiTech` / `LuxuryAtelier` / `MachineryWorks` / `OrdnanceWorks` / `MediaPress`）为皇家特许行业，开放 `noble_preferred_pool_bp`（如 `1500..=3500 bp`，即首都特许企业税后净利的 `15%–35%`）作为优先分红池，按签约贵族/总督的认购权重分配。
- **贵族/总督自利决策（`capital_syndicate.lua`）**：
  - 每年或宪章变更时，贵族计算 24 月期望净收益：
    - `U_join = E[首都优先分红] + E[封地矿/农/轻工因压低工资新增利润] + 签约安家金 - E[放弃本地高阶厂潜在利润]`
    - 若 `U_join > 0`：贵族**主动签约**（忠诚度 `+600 bp`，自动停止在本星扩建特许清单内的高阶行业，并主动对本星的启蒙/平等思潮施加 `ClassResist` 压制！）。
    - **资产人质化与叛乱惩罚**：签约贵族在 `CapitalSyndicate` 中累积的认购份额与首都股权（含 `patrimony` 跨星持仓）记在 `syndicate_members[house_id]`。一旦 `house.stance == Revolting`，优先分红即刻归零，冻结份额回归国库重新配售，实现**零硬编码的“造反即破产 + 外围缺军械高科”双重削藩**。
- **SFC 守恒不变量**：首都企业税后净利 $P$ 先按 `preferred_bp` 转入各签约 `AccountId::NobleHouse` / `AccountId::GovernorEstate`，余额再按原有 `corporate_market.rs` 规则分配给 `Corp` / `Households`；全过程严格 `transfer(DomesticFirm -> NobleHouse/GovernorEstate)`，`External` 零介入。

### 3.5 后期飞升路线相变钩子（`AscensionSignal`）
在 `PolitySocialState` 内维护 4 条（可扩展 JSON 驱动）飞升轨道的纯整数累积信号：
- `silicon_ascension_bp`（硅基合成）：需 `L1+L2+L3` 至少 3 层存在 `silicon` 标签思潮（总加权占比 `>= 18_000`）+ `machinery` 人均密度达标 + 母国公司 `FireControl/Thermal >= Gen.5`。
- `bio_ascension_bp`（基因淬炼）：需 3 层 `bio` 标签思潮 + `biomed_supplies` 密度达标 + 存在 `GenePaladin` 或活体虫舰残骸样本 + `ClosedLoopBiosphere >= Gen.4`。
- `noosphere_ascension_bp`（星海灵觉）：需深厚 `L1` 神秘信仰 + `cultural_media` 高覆盖 + 接触 `Starweave/InversewakeRift` 野生样本。
- `cosmopolitan_ascension_bp`（星城启蒙）：需高识字 `skilled_share_bp >= 7500` + `SpaceCity` 常驻百万级舰城 + 跨国专利/贸易深度。
- 达成阈值时设置 `ascension_ready_paths: BTreeSet<String>` 并写入关键帧日志，供未来飞升资料片无缝接管。

### 3.6 7 大文明自洽演化 AI（Zero Cheating）
- **地理禀赋自然分化**：每月并行评估本国 5 项可观测特征（平均首都跳数、矿/气/粮禀赋偏度、人均人口密度、邻国威胁度、母国 `Corp` 领先物理赛道），动态计算各思潮方向的适应度，并真实通过 `LaunchSocialSurvey -> StartSocialPilot -> ResolveSocialPilot` 试错筛选！
- **制度协同对齐器（`social_evolution_ai.lua`）**：当 AI 社会生态收敛到某一主导结构（如“高 `periphery_hops` + 高矿偏度 + 封建制”→ 凡尔赛核心-边缘；“紧凑高商贸 + 高识字”→ 启蒙宪政），协同器同步把 `policy` 税率、关税（原料零关税/成品高保护或全面互惠）、`CapitalSyndicate` 与 `1A` 议会转型策略对齐，避免“一边推启蒙一边拉满苛税自爆”。

---

## 4. 关键风险、边界陷阱与逃生舱

1. **风险 1：14 商品 / 12 行业引发开局小国经济死锁（如缺 `machinery` 导致所有工厂永远无法扩产 CapEx）**
   - **逃生舱**：所有行业维持最小 `BaseMaint` 退化路径（无 `machinery` 时可用 `1.6x alloys + minerals` 手工应急替代维修，仅丧失自动化加成与降速扩产）；开局首都默认赠送基础 `MachineryWorks / OrdnanceWorks / BiomedLabs / MediaPress` 起始规模 `installed_scale >= 1.0`。
2. **风险 2：思潮条目无限增多导致 400 年长程压测内存与耗时二次方膨胀**
   - **逃生舱**：严格执行每层活跃条目软上限（`8 / 16 / 10`）+ `adoption_bp < 200` 自动衰减裁剪清理，且 `PlanetSocialProfile` 仅对 `Operational` 星球计算，确保 400 年单月耗时恒定 `O(P * 34)`。
3. **风险 3：凡尔赛血汗矿星压榨过度引发全国瞬间连环叛乱死循环，或贵族永远不签约**
   - **逃生舱**：在 `capital_syndicate.lua` 中为优先股分红率设立动态推荐区间（预览直接标出“临界签约分红比”），并把 `biomed_supplies` 劳保配给设为血汗星的显式泄压阀；若外围连续 6 月矿石断供，AI 领主自动降压或派舰队巡狩。
4. **风险 4：玩家打开社会科学院看到几十个思潮节点陷入“信息过载”**
   - **逃生舱**：UI 严守**视觉优先 + 折叠次级明细**——主视图只突出显示：① 四层主流大节点（占比 `>= 15%`）；② 最多 3 条“当前最值得关注的民间新苗头 / 危机预警”；③ 正在进行的调研与试点实验进度及白话三栏结论卡；其余次生细微思潮折叠进 `<details class="v2-fold">`。
5. **风险 5：多核并行计算思潮扩散时跨星读写顺序破坏 `1T == 6T` 比特级确定性**
   - **逃生舱**：强制采用两阶段**只读快照并行计算（`&WorldV2` 按排序 `PolityId`/`PlanetId` 并行求每星 `Delta`）→ 主线程按 `BTreeMap` 字典序顺序写回**；并新增 1T vs 6T 比特级一致性回归测试。

---

## 5. 待进一步核验的开放问题

1. **社会商品价格弹性与既有 100 年压测平衡冲击**：新增 4 种商品并把 `machinery` 接入行业 `CapEx`、`armaments` 接入陆军后，现有 7 文明前 20 年的资本积累曲线与造船巨企 `Corp` 的合金供给竞争会不会导致前中期船厂缺合金？需要压测校准 `HeavyAlloy` 初始规模与配方系数。
2. **凡尔赛优先股分红池与现有 `patrimony.rs` 封地持股的叠加边界**：首都企业若同时存在 `Corp` 持股、`patrimony` 持股与 `CapitalSyndicate` 优先股，分红顺位与 `10_000 bp` 股权上限如何避免多重扣款或收益倒挂？
3. **试点实验（Pilot）如何做到“真正在试点星跑实测”又不因单星噪音误导玩家**：2–3 个月的单星实测若恰好撞上战争或全星际涨价，如何剥离外部扰动、向玩家准确归因是“模块有效”还是“刚好赶上行情好”？
4. **AI 试错成本与 7 国分化多样性验证**：在 10–20 个随机星图种子下，7 国是否真的稳定分化出至少 3–4 种截然不同的成熟社会生态（而非全部收敛到同一个最优解）？

---

## 6. MVP 优先的分阶段落地路线与可量化验收指标

- **Phase 0（数据契约与 12 行业 × 14 商品经济闭环）**：
  - 扩充 `macro_and_sectors.json`、`FirmSector`（+4 行业/+4 商品）、`ground_warfare.rs` 军械 BOM、`corporate_market.rs` 机械 CapEx 与技能分层字段；
  - **门禁**：全仓单测全绿、100 年压测 `0 mCr` 漂移、`0` 人口漂移、船厂战舰交付数较基线偏差 `< 15%`、`DailyLuaCalls == 0`。
- **Phase 1（四层活体思潮生态 + 社会科学院 4 步实证循环 + 预览端）**：
  - 实现 `social_ideology.rs`、`social_academy.rs`、首批 28 个跨四层基础与飞升先导模块（JSON+Lua）、商路传播、试点实测归因、`SeatCommand` / `SeatView` / `sc-cli` / Web UI 四层生态图与三栏白话诊断卡；
  - **门禁**：热重载修改 JSON/Lua 模块行为立即改变实测结果；`1T == 6T` 比特级一致；无闪烁 `morphHtml` 与 `sc-cli` 同房实时同步。
- **Phase 2（凡尔赛首都辛迪加阳谋 + 外围血汗工厂与思潮攻防）**：
  - 实现 `capital_syndicate.rs`、贵族/总督 NPV 自愿签约与叛乱冻结、外围劳工依附与 `cultural_media` 跨国倾销渗透机制；
  - **门禁**：单测证明贵族在分红达标时自愿签约并停止本地高科建设、叛乱时首都资产被瞬间冻结且外围因缺 `armaments` 战力受限；100% SFC 守恒。
- **Phase 3（7 国自然演化 AI + 飞升相变钩子校验 + 百年压测校准）**：
  - 实现 `social_evolution_ai.lua` 与制度协同对齐，跑 100 年 7 文明压测验证：
    - 至少 `>= 4` 种不同主流社会生态自然涌现（含至少 1 个凡尔赛集权帝国与 1 个启蒙/高识字政权）；
    - `sys / real < 0.20`，100 年总墙钟耗时较基线增幅 `< +15%`（`< 190s`）；
    - 至少 2 个文明在 Y070–Y100 自然点亮不同方向的 `AscensionSignal` 预留钩子。
