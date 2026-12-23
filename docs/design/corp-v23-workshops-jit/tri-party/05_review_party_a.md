# Stage 5 Blind Adversarial Review — Party A (Coordinator Independent Self-Critique)

## 1. 总体结论

**Verdict: `REVISE_BEFORE_IMPLEMENT`**

`04_merged_design_v1.md` 在架构骨架（7 类组件 × 7 座独立视觉车间 × 3 级总装厂 × 小船量产 / 中巨舰跨代一舰一型 × 零囤货 JIT 核价 × 多轴反最优解战斗）上高度契合用户愿景，但对标当前真实代码库（`vic3_economy.rs`, `contracts.rs`, `corp_industry.rs`, `corp_logistics.rs`, `military.rs`, `engine.rs`, `ai.rs`）存在 **4 个 BLOCKER 级工程/经济致命漏洞**与 **3 个 MAJOR 级可玩性/数值漏洞**：若直接照 v1 落地，会导致中巨舰军购必然违约、负关税补贴报价与扣款不一致、7 车间固定薪酬失控、以及 `DedicatedFlowLine` 免费反复切线套利与 `heatsink_bank` 占空比无闭式公式。必须全部修补收敛后再编码。

---

## 2. 分级缺陷清单 (`BLOCKER` / `MAJOR` / `MINOR`)

### [BLOCKER-A1] 7 车间 + 3 级总装厂导致月度固定薪酬 (`base_opex`) 语义撕裂，且 `OemOutsource` 缺少真实降本闭环
- **Target Section**: `04_merged_design_v1.md` §2.1, §2.4, §2.5, §3 Open Risk 2
- **Failure Trace**:
  1. 现有 `vic3_economy.rs:1927` 按 `(bays * 160 + extra_workshop_lvls * 40 + 100)` 结算月度固定运维费。
  2. v1 将船坞改为 `Small=2, Medium=1, Capital=0`（总泊位=3），同时把车间从 4 座扩为 7 座（满级额外等级从 `4*3=12` 涨到 `7*3=21`）。
  3. 一旦玩家扩建 1 座 `Capital Megadock` 并把 7 车间都升到 Lv.2，`base_opex` 飙升至 `4*160 + 7*40 + 100 = 1020/月`（开加班高达 `1479/月`）；而把某个低频车间切为 `OemOutsource` 竟然完全不减固定月费，导致 `OemOutsource` 变成纯负面废案！
  4. 此外 `corp_logistics.rs:536` 的外环分部 `ForwardShipyard` 仍直接 `corp.shipyard_bays += 1`，与新 `assembly_yards: BTreeMap<YardScale, AssemblyYardState>` 完全脱钩。
- **Concrete Fix**:
  - 用明确的分级/分模式纯整数固定运维公式替代旧公式：
    - 总装厂泊位运维：`Small` `85/月/泊位`、`Medium` `155/月/泊位`、`Capital` `240/月/泊位`（开局 `2*85 + 1*155 = 325/月`，与旧 V2.2 平衡锚完全吻合！）；
    - 组件车间基础运维：每座 `OemOutsource` 仅 `10/月`（休眠保留接口，显著省固定开支！）、`FlexibleJobShop` `22/月 + (level-1)*24`、`DedicatedFlowLine` `30/月 + (level-1)*28`；
    - 加上总部基础管理费 `50/月` → 开局 Day 0（2 Small + 1 Medium + 7×Lv1 Flexible）合计 `325 + 154 + 50 = 529/月`（旧版 `3*160 + 100 = 580/月` 甚至略更健康），并且将非核心车间切为 `OemOutsource` 立刻实打实节省 `12..90/月` 固定开支！
  - `ForwardShipyard` 外环分部统一计入 `YardScale::Small` 扩充 +1 泊位并同步 `shipyard_bays` 汇总值。

### [BLOCKER-A2] NPC 造船局锚点工期与 Corp 中巨舰工期错配，导致军购 RFQ 必违约或必败给 NPC
- **Target Section**: `04_merged_design_v1.md` §2.4, §2.5, §3 Open Risk 1
- **Failure Trace**:
  1. 现有 `contracts.rs:64-85` 的 `build_npc_anchor_quote` 设定巡洋舰 `55d/艘`、战列舰 `80d/艘`，而 v1 把玩家公司巡洋舰设为 `75–95d`、战列舰设为 `165–210d`。
  2. 若领主发布 1 艘战列舰军购且截止日为 `now + 120d`（看似合理），玩家公司根本无法在 120 天内造完（哪怕加上 `enforce_overdue_contract_defaults_day` 的 30 天宽限期，第 150 天就会被强制清算 `Defaulted` 并没收托管款，而船第 185 天才完工！）。
  3. 即使 `PublishRfq` 强加了截止日下限，NPC 造船局若仍只花 `80d` 就能交 1 艘战列舰，领主在战争期永远不会把大船单给玩家公司！
- **Concrete Fix**:
  - 统一宇宙物理工期尺度：同步调整 `contracts.rs::build_npc_anchor_quote` 的 `delivery_days_per_ship`（`Corvette 18d / Mining 16d / Freighter 18d / Destroyer 55d / Colony 68d / Cruiser 98d / Battleship 195d`），略慢于玩家优化后的对应级别总装厂（玩家 Small `8–15d`、Destroyer `42–50d`、Cruiser `75–92d`、Battleship `165–195d`）。
  - `PublishRfq` 强制执行基于 `YardScale × quantity` 的最小合理工期下限：`min_days = base_scale_days(hull) * ceil(quantity / scale_parallel_hint) + 15d`，同时在 `AwardRfq` 阶段给予玩家明确工期提示。
  - 在现有 90 天 E2E 单测中，若测试军购巡洋舰则将单测推进天数与 RFQ 截止日同步到新巡洋舰工期（或保留小舰快捷单测 + 新增中/巨舰专项工期单测）。

### [BLOCKER-A3] 负关税（进口补贴）报价与实扣撕裂 + 硬进口禁运被走私默认击穿
- **Target Section**: `04_merged_design_v1.md` §2.5, §3 Open Risk 3
- **Failure Trace**:
  1. 当领主对某战略资源（如 `superconductors`）设 `-20%` 进口补贴（负关税）但帝国国库余额只剩 `20` 信用时：
     - `jit_quote_material_line` 按全额 `-20%` 补贴折算了 `unit_effective_price` 和 `grand_total_cash_due`；
     - 实际执行 `jit_procure_materials` 时，为守恒 `Ledger I3`（国库非负），只能从国库转 `20` 信用，但外部贸易门仍全额扣了 `external_leg`，导致公司**实际净支出高于报价单 `grand_total_cash_due` 甚至超过用户确认的 `max_quote_total`**！
  2. 另一方面，若领主下达了**硬进口禁运 (`import_embargo = true`)**，允许 `SmugglingLevel::Aggressive` 直接通过常规 JIT 渠道无限采购被禁运物资，会彻底废掉领主对公司的战略贸易制裁筹码。
- **Concrete Fix**:
  - **补贴国库实额上限前置进报价器**：`jit_quote_material_line` 在逐行核价时传入剩余可用国库补贴池 `remaining_polity_subsidy_budget`（按实际 `world.ledger.balance(&AccountId::Polity(host_pid))` 实时扣减），报价单里的 `tariff_or_subsidy_total` 和 `grand_total_cash_due` 与执行期实扣做到 **100% 逐毫一致**！
  - **硬禁运绝对不可被常规走私穿透**：`import_embargo = true` 严格封死所有国际 JIT 采购通道（包括 `Aggressive` 走私，走私仅规避常规正关税而非硬禁运），迫使公司切到国内市场采购、动用自持特许矿权自产矿抵扣，或游说领主解禁！这让领主的禁运工具与公司的矿权/自研国产替代真正形成博弈闭环。

### [BLOCKER-A4] JIT 零囤货模式下的长周期订单违约/取消、流动资金与贵族单衔接漏洞
- **Target Section**: `04_merged_design_v1.md` §2.4, §2.5, §3 Open Risk 5
- **Failure Trace**:
  1. 在旧版囤货模式里，公司可以提前囤矿再用留置（`lien`）抵债；在 JIT 零囤货模式下，若公司接下一笔造价 `4,000` 的战列舰国家军购或贵族单，旧的 `20% Advance` 仅提供 `800–1,000` 预付款，而 JIT 要求在开造日一次性全额结清所有材料款，极易把前期现金流卡死。
  2. 如果玩家取消或放弃一艘造到 40% 的中/巨型舰，若退还材料到仓库则直接变成**“下单再取消”变相囤货漏洞**；若完全不退且不提供安全退路，误点一艘 200 天战列舰就会永久锁死唯一巨型泊位。
- **Concrete Fix**:
  - **零囤货取消/拆解规则 (`CancelShipBuild` 或默认规则)**：首版明确取消在建舰**严禁返还任何实物材料入仓**；若后续需要取消订单（或合同违约拆解），仅允许以“废钢残值回收”通过 `External(TradeGate) -> Corp` 按已付材料成本的 `45%` 折现回笼现金（且仅限无活跃军购/贵族托管绑定的自建单），既杜绝变相囤货，又严格守恒 `I1–I4`！
  - **军购预付款按尺度微调**：保持小舰 `Advance 20% / Progress 30% / Retention 50%` 不变，对中/巨型舰军购提升至 `Advance 35% / Progress 30% / Retention 35%`（总托管仍 100% 在 `AwardRfq` 锁定，零额外发币），精准缓解长周期大船的 JIT 首日备料流动资金压力；并保留企业债 (`IssueCorpBond`) 作为大项目融资杠杆。

### [MAJOR-A5] 旧代码全链路囤货假设未列出完整清扫清单（`ai.rs` / 试车台 / 大修 / 工装 / 现有单测）
- **Target Section**: `04_merged_design_v1.md` §2.5
- **Failure Trace**:
  1. 若仅在 `engine.rs` 硬拒绝 `MarketTrade(buy)` 和 `QueueFactory`，但忘记改造：
     - `corp_science.rs::run_component_bench_test`（仍检查 HQ 仓库库存 → 零库存直接报错，整个科研闭环瘫痪！）；
     - `corp_industry.rs::unlock_tooling_improvement`（仍扣 HQ 库存 → 永远解不开工装！）；
     - `corp_logistics.rs::service_naval_overhaul`（仍扣 HQ `alloys/armor_plate` → 永远修不了军舰！）；
     - `ai.rs`（AI 公司仍疯狂发 `MarketTrade(buy)` 和 `QueueFactory` → AI 公司 120 个月零产出破产！）；
     - `engine.rs` 集成测试中直接发送 `MarketTrade(buy)` 的旧断言。
- **Concrete Fix**:
  - 把上述 5 处全部列入 Phase 1 强制改造清单：`run_component_bench_test`、`unlock_tooling_improvement`、`service_naval_overhaul` 全部统一接入 `vic3_economy::jit_procure_materials`；改造 `ai.rs` 删除 `MarketTrade(buy)` / `QueueFactory` 循环并改用 `ConfigureComponentWorkshop` + `ExpandAssemblyYard` + JIT `StartShipBuild`；将旧单测里的 `MarketTrade(buy)` 断言升级为“验证 `MarketTrade(buy)` 被拒 + 验证 JIT `StartShipBuild` 实时扣款与关税结算”。

### [MAJOR-A6] `DedicatedFlowLine` 免费瞬时切线套利与 7 车间操作疲劳
- **Target Section**: `04_merged_design_v1.md` §1, §2.1, §2.5
- **Failure Trace**:
  1. 如果切换 `ConfigureComponentWorkshop` 免费且无冷却，玩家完全可以在点“造 A 船”前 1 秒把 7 车间切到 `DedicatedFlowLine([A的部件])` 拿满 `-10% 料 / -30% 工时`，下单后下一秒立刻切到 `[B的部件]`，彻底消解了“小船标准化专精产线 vs 中大船柔性定制工坊”的战略取舍！
  2. 反之，如果每次造小船都要求玩家手动点 7 次车间逐个填 `assigned_component_ids`，UX 会极其繁琐。
- **Concrete Fix**:
  - **换线成本与工装锁定期**：切换进 `DedicatedFlowLine` 或更改已锁定 `assigned_component_ids` 收取固定换线工装费 `120` 信用（`Corp -> Households`，记入 `cogs`），且触发 `15` 天换线磨合冷却（磨合期内按 `FlexibleJobShop` 折算，满 15 天自动进入 `DedicatedFlowLine` 满额红利！）；切往 `FlexibleJobShop` 或 `OemOutsource` 免冷却费仅清空专用锁件。
  - **一键配线 UX**：在 UI 与 `sc-cli` 提供一键快捷指令或前端辅助按钮（由单条命令 `AlignWorkshopsToBlueprint` 或依次调用 `ConfigureComponentWorkshop` 展示总换线费确认），让玩家 1 次点击即可把小船主力产线锁到某量产型蓝图上，彻底消除 7 次重复点击疲劳。

### [MAJOR-A7] `duty_bp` 与 7 类组件多轴反最优解缺少闭式整数公式，存在被单维堆叠击穿的风险
- **Target Section**: `04_merged_design_v1.md` §2.2, §2.3
- **Failure Trace**:
  1. v1 提到 `heatsink_bank`（封闭吸热罐）零红外特征适合隐身突袭、但持久战 `duty_bp` 低；`ablative_mirror` 抗激光但怕磁轨；`neural_auto_bridge` 省人但怕 EW 干扰。
  2. 若未在规范中冻结精确的纯整数公式（含具体基点阈值与 `military.rs` 逐回合衰减逻辑），实现时很容易出现“高能量密度聚变堆 + 隐身壳 + 激光 + 吸热罐”通吃所有场景，或者 `ew_firecontrol` 数值太弱形同虚设。
- **Concrete Fix**:
  - 在 `06_final_design.md` 中冻结 100% 精确的纯整数公式：
    - `duty_bp`：当 `heat_diss >= heat_gen` 且采用稳态散热器（`droplet_fin / cryo_microchannel`）时 `duty_bp = 10_000`；若主要靠 `heatsink_bank`（相变吸热罐），前 2 回合全功率 `10_000`，第 3 回合起按 `duty_bp = clamp(5_500 + steady_diss_ratio * 4_500, 5_800, 9_200)` 衰减（逼迫远征持久战舰选开放散热翼，而隐身刺客舰主打 1–2 回合高爆发！）；
    - `ew_jam` 放大系数：全自动无人桥（`automation_bp >= 3500`）遭受净 EW 压制时命中惩罚 `×1.6`（`16_000 bp`），迫使高自动化省人舰队要么带 `ew_firecontrol` 护航，要么给主力旗舰保留人工指挥核心 `manual_cic`！
    - 武器分型结算：`railgun` 吃 `kinetic_resist_bp` 且对高 `evasion_bp` 小舰有追踪惩罚；`laser` 无视 60% `evasion_bp` 但被 `thermal_resist_bp`（如 `ablative_mirror` `+3500 bp`）大幅削减；`missile` 被敌方全舰队 `screen_bonus_bp`（`point_defense`）按实数拦截后仅漏网弹造成伤害！
    - 强制编写 `anti_dominant_meta_pareto_matrix_holds` 自动化回归单测，对 4 种典型任务/对抗场景（高速隐身袭扰、激光护卫驱逐、重装磁轨战列对决、导弹饱和攻防）逐一计算收益矩阵，断言 **不存在任何单一配装在全部 4 场景均居第一（`∩s argmax U_s(x) = ∅`）**！

### [MINOR-A8] Open Risk 4 收敛：车间直接 JIT 消耗 L1 工业品，矿权/区域精炼作为垂直抵扣源
- **Target Section**: `04_merged_design_v1.md` §3 Open Risk 4
- **Concrete Fix**:
  - 7 座组件车间统一以 **10 商品市场中的 L1 工业材料（`alloys`, `composites`, `superconductors`, `armor_plate`, `energy`, `minerals`, `rare_gas`）** 为直接 JIT 核价清单——不另建复杂二层原料转化菜单，确保领主的每一种工业品关税/禁运与星球工业建筑直击公司成本。
  - 同时，公司持有的**特许矿权 (`Concession`) + 深空采矿船 + 区域精炼分厂 (`RegionalRefinery`) + 自营货船转运回总部的矿产与合金**，在任何 JIT 报价中优先 **1:1 免费抵扣** (`concession_credit_qty`)，多余部分仍可用 `MarketTrade(sell)` 变现——既彻底禁绝“市场买货囤积投机”，又让矿权、采矿船、货船和区域精炼厂成为对抗领主高关税/禁运的核心垂直整合利器！

---

## 3. 过度设计与多方拼盘裁剪审计

1. **坚决砍掉“在建舰中途换装部件”**：维持 Party B 提出的 Freeze-on-Keel（开造即冻结单舰 `ShipOriginV2`），用「一键克隆派生 `Block II` 蓝图并自动高亮最新认证部件」实现“跨代技术演进”，节省大量状态机复杂度且零账本风险。
2. **坚决保留 7 车间开局全部可用（默认 `Lv.1 · FlexibleJobShop`）**：绝不锁死开局造船流程让玩家先花 3 个月盖 7 个空车间；战略深度体现在**升级哪几座核心车间**、**把哪几座锁为 `DedicatedFlowLine` 服务小船量产**、以及**把哪几座非核心车间切为 `OemOutsource` 降固定开支**。
3. **砍掉旧 `QueueFactory` 与手工 `MarketTrade(buy)` UI 入口**：避免界面上同时残留“囤货仓库交易”和“JIT 即时订货”两套互相打架的心智模型；原“采购/市场”位置改为只读的**「实时物价与关税禁运行情板」+ 矿权自产余矿挂卖**。

---

## 4. 证据与实现盲区

- **历史存档与旧 `SeatCommand` 反序列化兼容性**：将 `ComponentCategory` 从 6 类扩展为 7 类（`Avionics -> Control`、`Payload -> HullShell + Cabin`），必须加完备的 `#[serde(alias = ...)]` 并在 `init_corp_workshops()` / 反序列化加载时对旧 4 车间或空 `assembly_yards` 自动迁移补齐，确保现有 `storage` SQLite 存档读档与既有测试零崩溃。
- **前端 `dom_morph.js` 零闪烁与 10 张图预加载**：7 座组件车间 + 3 级总装厂共 10 张专属美术图需统一控制在 1280px JPEG (`~120–220KB/张`)，并在 `corp_v2_ui.js` 全部使用 `decoding="sync"` 与固定长宽比容器，防止高频 Patch 帧重绘闪动或布局抖动。

---

## 5. 最值得保护的核心设计 (Top 3)

1. **1:1 的 7 组件车间 × 3 级总装厂（10 张专属工业视觉）**：直觉极强，玩家一眼看懂“推进/堆芯/船壳/舱室/飞控/热控/武备”分别在哪条产线生产、最终进哪级船坞合拢。
2. **时间维度自然涌现“小船量产 vs 中巨舰一舰一型”**：不是硬编码禁止造两艘一样的大船，而是通过真实工期尺度（Small `8–15d` + `-25%` 学习曲线 vs Medium `42–92d` / Capital `165–195d` + `0%` 整舰学习折扣）+ 持续科研迭代 + `ShipOriginV2` 铭牌 + `Block II` 一键派生，让大舰“每条都不一样”成为必然涌现的史诗感！
3. **纯 Rust 权威 JIT 核价器 (`/api/v2/order.quote` + `sc-cli order-quote`) 与零囤货铁律**：彻底把玩家从倒买倒卖囤货的杂务中解放出来，回归“搞物理科学 → 磨原型测试 → 攒多用途舰船 → 排专精产线 → 实时核价直订开造”的硬核工业乐趣。
