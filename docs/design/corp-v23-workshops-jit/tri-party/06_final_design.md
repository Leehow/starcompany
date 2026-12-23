# Final Hardened Design Specification — StarCompany V2.3 (`06_final_design.md`)

> **Co-Designed via `tri-party-design` (`standard` preset: `lit=off | review=on | proposal=off | save=dir`)**
> - **Party A**: Host Agent (Coordinator)
> - **Party B**: OpenAI Codex CLI (`gpt-6.3-astra`, Wave 1 Draft `medium` + Wave 2 Blind Adversarial Review `high`)
> - **Status**: **APPROVED FOR IMPLEMENTATION** — 100% of `BLOCKER` (10/10 across Party A & Codex) and `MAJOR` (10/10) defects closed below.

---

## 1. Review Closure Matrix (Stage 5 → Stage 6)

| ID | 来源 | 严重级 | 缺陷摘要 | 处置状态 | 最终落地方案 |
|---|---|---|---|---|---|
| **B1** | Codex | BLOCKER | `order.quote` 返回 `quote_hash` 但 `StartShipBuild` 未校验，易发生报价后关税/渠道静默偏移 | **Accepted & Fixed** | 统一 `OrderIntent → QuotePlan → Commit`：`StartShipBuild` 新增 `expected_quote_hash: Option<String>` + `max_quote_total: Option<Milli>`。Web UI 与 `sc-cli order-quote` 下单必带 `expected_quote_hash`；`RoomActor` 权威重算，哈希不一致立刻返回 `QuoteStale` 且零状态变更！ |
| **B2** | Codex | BLOCKER | `vic3_economy.rs` 草稿先 `commit_batch` 后对库存扣减使用 `let _ = ...`；国内市场供给口径模糊 | **Accepted & Fixed** | 引入纯预检 `SettlementPlan`：扣款前严格验证现金、自产矿库存、国内供给、泊位与合同资格；任何失败零账本/库存/ID 副作用。明确国内市场采用“优先消耗官营/市场挂单现货 + 超额由民间产业弹性补足（记入国内 `monthly_demand` 推升下月国内价格，货款入 `Households`）”。 |
| **B3 / A3** | Codex + A | BLOCKER | 负关税进口补贴各行重复读取全额国库余额导致报价与实扣撕裂；征用 `Advance` 已拨给公司而非留在托管户 | **Accepted & Fixed** | 报价器按确定性排序的 `resource_id` 顺序维护递减的 `remaining_subsidy_budget = balance(Polity)`，并基于**实际可兑现补贴**重新比较国内 vs 国际最便宜渠道，保证报价与实扣 100% 逐毫一致！同时 `jit_procure_materials` 统一从 `AccountId::Corp` 结算（国家中/巨型舰军购在 `AwardRfq` 时提高 `Advance` 至 `35%`，直接注入公司作为备料流动资金；若托管 `Advance` 仍有残余仅先核验实额再动用）。 |
| **B4 / A3 / A4** | Codex + A | BLOCKER | 禁囤货旁路（旧自由仓抵扣、`RegionalRefinery` 入自由仓、违约军购在建舰转私有外销、硬禁运被走私穿透） | **Accepted & Fixed** | (1) `MarketTrade(buy)` 与 `QueueFactory` 在权威入口硬拒绝；开局公司 `0` 囤货。(2) 仅允许自持特许矿权开采及区域精炼产出的矿石/合金抵扣 JIT 订单或 `MarketTrade(sell)` 变现。(3) 硬禁运 (`import_embargo = true`) **绝对不可穿透**（`Aggressive` 走私仅影响正常开放渠道的关税逃避与查缉热度）。(4) `enforce_overdue_contract_defaults_day` 违约时，国家资助的在建军购舰严禁转私有外销，直接收归政权折算报废/移交（零私有化套利）；普通自建单取消严禁退还任何实物材料入仓（仅可按 45% 已付料款走 TradeGate 残值清退现金，守恒 `I1–I4`）。 |
| **B5 / A6** | Codex + A | BLOCKER | 7 车间若仅做价格乘数则无产能互斥；`DedicatedFlowLine` 免费瞬时切线可无限套利 | **Accepted & Fixed** | (1) 每座自制组件车间维护真实的**订单专属组件工时队列 (`WorkshopOrderTaskV2`)** 与有限日产能；`ShipyardJobV2` 拆分为 **Stage 0（组件车间排产）→ Stage 1–3（总装厂合拢与试航）**；只有该单全部自制部件完工，总装厂泊位才开始合拢！选择 `OemOutsource` 则直接跳过自制产能排队（用加价换取绕开瓶颈车间！）。(2) `order.quote` 精确输出 `workshop_wait_days`、`assembly_days`、`total_estimated_days` 和 `bottleneck_workshop_id`。(3) 切入或修改 `DedicatedFlowLine` 收取 `120` 信用工装换线费并触发 `15` 天换线磨合冷却（已有在制任务保留旧快照）。 |
| **B6** | Codex | BLOCKER | 现存 `corp_science.rs:1591` 海试直接把 `law.true_sweet_spot_bp` 写入 `law.samples` 泄露给公开 `SeatView`！ | **Accepted & Fixed** | 立即修复 `record_whole_ship_sea_trial_feedback`：改用该舰实际安装的公开部件参数（`tuning_bp` 与实测 `innovation_score_bp`）生成样本，**严禁接触任何 `true_*` 坐标**！取消战列舰无依据的 `2×` 奖励，改按首次验证的 `(hull_class, certified_rev_signature)` 去重记录，杜绝改名刷科研！并新增专门的秘密数值防泄露单测。 |
| **A1 / M7** | A + Codex | BLOCKER / MAJOR | 7 车间 + 3 级总装厂若沿用旧工时/用工/运维公式，Day-0 用工暴涨 62%（520→840）、固定薪酬失衡、`OemOutsource` 无降本 | **Accepted & Fixed** | 彻底重标定用工与月固定运维：<br>• **总装泊位**：`Small` 85人/85月费、`Medium` 140人/155月费、`Capital` 220人/240月费（开局 2S+1M = 310人 / 325月费）；<br>• **组件车间**：`OemOutsource` 8人/10月费、`FlexibleJobShop` 28人(+12/级)/22月费(+24/级)、`DedicatedFlowLine` 36人(+16/级)/30月费(+28/级)；<br>• **Day-0 总计**：用工 `310 + 7×28 = 506` 人（原 `520` 人，零冲击！），固定月费 `325 + 154 + 50 = 529`（原 `580`，且切 `OemOutsource` 立省固定用工与月费！）。 |
| **A2 / M2** | A + Codex | BLOCKER / MAJOR | NPC 造船局工期（巡洋 55d / 战列 80d）与玩家中巨舰工期错配；旧代码多处直接读 `shipyard_bays` 汇总值 | **Accepted & Fixed** | 统一全宇宙物理工期尺度：NPC 锚点同步至 `Corvette 18d / Destroyer 52d / Cruiser 95d / Battleship 190d`；所有排产、贵族单、分厂扩建（`ForwardShipyard` 扩 `Small` 泊位）、征用及 RFQ 校验统一经 `YardScale::for_hull(hull)` 与 `plan_feasible_build()` 检查对应级别总装厂产能，彻底废除按汇总 `shipyard_bays` 决策！ |
| **M1** | Codex | MAJOR | 组件迭代会原地改回 `Draft` 并覆盖旧版参数，`installed_summary: Vec<String>` 无法还原历史版本 | **Accepted & Fixed** | 认证时写入不可变快照 `certified_snapshots: BTreeMap<String, CertifiedComponentSnapshotV2>`（键 `"{id}@r{rev}"`）；开造即冻结结构化 `ShipOriginV2`（含 `hull_serial`, `block_label`, `keel_laid_day`, `commissioned_day`, `yard_scale`, `installed_components: Vec<InstalledComponentSnapV2>`）。`CloneBlueprintBlock` 基于旧蓝图派生 `Block N+1` 并在 UI/CLI 自动标出可升级的最新认证部件。 |
| **M3 / M4 / A7** | Codex + A | MAJOR | 满载校验与 `duty_bp` 冲突；混装武器不能单靠 `weapon_doctrine`；舰队光环叠加无上限；导弹与 PD 单位不统一；攻城绕过新战斗模型 | **Accepted & Fixed** | 见 §2.3 精确纯整数闭式公式：分离基础负载（100% 强制通过）与武器峰值负载（决定 `sustained_duty_bp` 与 `burst_rounds`）；在 `FrozenShipSpecs` 冻结 `kinetic_firepower_milli / thermal_firepower_milli / missile_firepower_milli / pd_intercept_milli` 及各抗性/EW 字段；舰队指挥光环取 `max`（不叠加）；每轮防空总池只消耗一次；舰战与星堡攻城共用统一武器输出函数；全部战斗中间值用有符号 `i128` 并设显式 `default_10000_bp()` 防止 `u32` 下溢和反序列化归零。 |
| **M5** | Codex | MAJOR | 仅测 `∩s argmax = ∅` 偏弱 | **Accepted & Fixed** | 编写多维反支配矩阵单测 `anti_dominant_meta_pareto_matrix_holds`：覆盖 5 大异质场景（高速隐身袭扰、高速激光清剿护卫群、重装磁轨战列对决、导弹饱和 vs 近防防空网、高自动化低人力远征 vs 电子战压制），同预算/同指挥容量比较，断言：**无任何单一配装在 ≥3 个场景居首，且每个专精原型都在其主战场以显著优势击败通吃型配装！** |
| **M6** | Codex | MAJOR | 区分自然涌现技术代际 vs 强制差异；防改名刷科研 | **Accepted & Fixed** | 允许合理复造；小船享受强学习曲线（按开造序次 `idx = 0..10` 精确定义 `L(idx) = max(7500, 10000 - 250*idx)`，满 10 艘封顶 `-25%` 总装工时与 `-10%` 非原材料成本）；中/巨型舰 `0%` 整舰学习折扣且强制 `units = 1`。海试科研反馈按 `(hull_class, certified_rev_sig)` 去重，严禁改名刷科研。 |
| **A5** | A | MAJOR | `ai.rs` / 试车台 / 工装 / 军舰大修 / 旧单测仍依赖手工囤货 | **Accepted & Fixed** | 全部迁移至 `vic3_economy::jit_procure_materials`：`run_component_bench_test`、`unlock_tooling_improvement`、`service_naval_overhaul` 全线 JIT 零囤货；重写 `ai.rs` 为车间配置 + 分级扩坞 + JIT 造船；升级旧 `engine.rs` 测试断言。 |
| **m1 / m2 / m3** | Codex | MINOR | 学习曲线口径、`CloneBlueprintBlock` 字段名与 `units` 边界、`u32` 下溢与旧存档 `Payload` 迁移 | **Accepted & Fixed** | 统一 `SeatCommand` 字段；小船可批量排产（`units` 逐艘进入小船队列或默认 1），中巨舰强制 `units = 1`；所有 `duty_bp` 默认 `10_000`；新增 `migrate_corp_v23` 按子类型精准迁移旧 `Payload`（装甲/龙骨→`HullShell`，其余→`Cabin`）及旧 4 车间/平铺船坞。 |

---

## 2. Final Hardened Architecture & Formulas

### 2.1 7 Component Categories × 7 Dedicated Visual Workshops × 3 Size-Scaled Final Assembly Yards

| # | `ComponentCategory` | Serde Alias | 专精车间 ID | 车间名称 | 专属美术文件 | 典型子类型（多轴权衡） |
|---|---|---|---|---|---|---|
| 1 | `Thruster` | — | `propulsion_shop` | 推进引擎车间 | `web/assets/workshop_propulsion.jpg` | `chemical_vector`（高机动/低Δv）、`plasma_pinch`（均衡）、`ion_cruiser`（高Δv/低机动）、`fusion_torch`（高推高Δv/极重极热高超导） |
| 2 | `Reactor` | — | `power_shop` | 能源反应堆车间 | `web/assets/workshop_power.jpg` | `fission_pile`（廉价皮实低热）、`compact_fusion`（高持续功率/高热高超导）、`capacitor_pulse`（轻量化高爆发 2 回合/持续供电低） |
| 3 | `HullShell` | `hull` | `structures_shop` | 船壳与装甲铸造车间 | `web/assets/workshop_structures.jpg` | `composite_ceramic`（高动能抗性/重）、`ablative_mirror`（高激光热抗 +3500bp/弱穿甲）、`nanoweave_frame`（轻质 -20% 质量高机动/薄甲）、`stealth_ram`（低特征高闪避 +1800bp/低HP昂贵） |
| 4 | `Cabin` | `payload` | `habitat_shop` | 功能舱室制造车间 | `web/assets/workshop_habitat.jpg` | `crew_habitat`（日补给 -35%）、`damage_control`（战损减免 +1800bp）、`flag_command`（舰队命中光环 +700bp 取最高）、`fuel_bunker`（高Δv燃料）、`cargo_bay`、`mining_rig`、`colony_pod` |
| 5 | `Control` | `avionics` | `electronics_shop` | 飞控与航电洁净车间 | `web/assets/workshop_electronics.jpg` | `manual_cic`（低电/零超导/高抗干扰 +2000bp/满员）、`neural_auto_bridge`（省员 -40%/高电超导/极易受EW压制 -1200bp）、`ew_firecontrol`（高命中 +1100bp + 主动EW压制 +1800bp/高耗电不省员） |
| 6 | `Radiator` | — | `thermal_shop` | 热控与散热器车间 | `web/assets/workshop_thermal.jpg` | `droplet_fin`（稳态散热/增质量特征）、`cryo_microchannel`（最高稳态散热/贵重超导）、`heatsink_bank`（封闭吸热零红外特征 +1000bp闪避/2回合爆发后持久占空比下降） |
| 7 | `Weapon` | — | `ordnance_shop` | 重型武备兵工厂 | `web/assets/workshop_ordnance.jpg` | `railgun`（高动能穿甲/慢追踪难打小船）、`missile`（高齐射/受敌全舰队PD拦截）、`laser`（高追踪克小船/极高电热且被镜面壳克制）、`point_defense`（低对舰伤/强舰队反导拦截池） |

**3 Size-Scaled Final Assembly Yards (`YardScale`)**:
- **`YardScale::Small` (`yard_slipway.jpg`, 小型舰流水滑道总装厂)**:
  - 适用舰型：`Corvette`, `Mining`, `Freighter`
  - 初始泊位：`2`，扩建资本支出：`900`（单泊位日工时 `30h`，用工 `85` 人，固定月费 `85`）
  - 典型周期：`8–15 天`（成熟流水线可压至 `6–8 天`）
  - 整舰系列学习曲线：`idx = prev_built_or_queued`（0 起算），`L(idx) = max(7500, 10000 - 250 * min(idx, 10))`（第 11 艘起满额 `-25%` 总装工时与 `-10%` 非原材料成本）
- **`YardScale::Medium` (`yard_drydock.jpg`, 中型舰轨道干船坞总装厂)**:
  - 适用舰型：`Destroyer`, `Colony`, `Cruiser`
  - 初始泊位：`1`，扩建资本支出：`1,600`（单泊位日工时 `26h`，用工 `140` 人，固定月费 `155`）
  - 典型周期：驱逐 `42–52 天`、殖民 `50–60 天`、巡洋 `75–92 天`
  - 整舰系列学习曲线：**`0%`**（每艘皆可基于最新科研派生 `Block II/III`，强制 `units = 1`）
- **`YardScale::Capital` (`yard_megadock.jpg`, 巨型主力舰干船坞总装厂)**:
  - 适用舰型：`Battleship`
  - 初始泊位：`0`（需企业资本积累后扩建解锁），扩建资本支出：`1,800`（单泊位日工时 `22h`，用工 `220` 人，固定月费 `240`）
  - 典型周期：`165–195 天`（5.5–6.5 个月）
  - 整舰系列学习曲线：**`0%`**（强制 `units = 1`，一舰一铭牌一时代）

### 2.2 Real Per-Workshop Queue, Production Line Modes & Retooling
- 每座组件车间均具备：
  - `level: u8` (`1..=4`)，`base_daily_labor: u32`（`14..20h/d`），实际日工时按 `base * (10000 + (lvl-1)*5000) * shift * wf_eff` 计算；
  - `line_mode: ProductionLineMode`:
    - **`DedicatedFlowLine`（专精流水线）**：锁定 `assigned_component_ids`（最多 `level * 2` 个认证组件）；命中锁定组件时享 **`-10%` 部件材料耗损、`-30%` 部件制造工时、`0%` 换型加价**；切入或更改锁件收 `120` 信用换线费并触发 `15` 天换线磨合冷却（`retool_days_left`，期间按柔性工坊折算）。
    - **`FlexibleJobShop`（柔性定制工坊，默认）**：可承制本车间任意认证自研部件，`+8%` 换型工装溢价、`-10%` 部件工时，零换线冷却。
    - **`OemOutsource`（外包采购接口）**：仅需 `8` 人 / `10` 月费维护对接，跳过本车间自制工时排队，标准件加收 `+26%` 外包加价（专有未公开自研部件不可外包，退回小批量手工作坊 `+18%` 溢价并占用工时）。
- **两段式真排产 (`Stage 0 → Stage 1..3`)**：
  - `StartShipBuild` 确认后，为每类需自制的组件向对应车间投入一条订单专属 `WorkshopOrderTaskV2`（FIFO 消耗真实车间日产能）；
  - 当该 `ShipyardJobV2` 关联的全部 `WorkshopOrderTaskV2` 清零后，才进入对应级别总装厂泊位合拢（`Stage 1→2→3`）！

### 2.3 Exact Pure-Integer Multi-Axis Combat & Physics (`military.rs` + `corp_industry.rs`)
- **基础供电/散热硬约束 vs 武器持续占空比 (`sustained_duty_bp` & `burst_rounds`)**：
  - 基础负荷（`base_power_draw = non_weapon_power`, `base_heat_gen = non_weapon_heat`）必须满足 `power_gen >= base_power_draw` 且 `steady_heat_diss >= base_heat_gen`（否则蓝图非法）；
  - 武器峰值需求（`weapon_power_draw`, `weapon_heat_gen`）由剩余稳态电力与散热支撑：
    - `power_duty = clamp((power_gen - base_power_draw) * 10000 / max(1, weapon_power_draw), 3500, 10000)`
    - `heat_duty = clamp((steady_heat_diss - base_heat_gen) * 10000 / max(1, weapon_heat_gen), 3500, 10000)`
    - `sustained_duty_bp = min(power_duty, heat_duty)`（无武器民船固定 `10_000`）；
  - 若装配 `heatsink_bank` 或 `capacitor_pulse` 且存在吸热/脉冲电容容量，赋予 `burst_rounds = 2`（战斗前 2 轮占空比拉满 `10_000 bp`，第 3 轮起回落至 `sustained_duty_bp`！）。
- **分型武器冻结与全舰队防空/EW/光环结算（全有符号 `i128`，零 `u32` 下溢）**：
  - `FrozenShipSpecs` 新增 `#[serde(default)]` 字段（`sustained_duty_bp` 使用 `default_10000_bp`）：
    - `kinetic_firepower_milli`, `thermal_firepower_milli`, `missile_firepower_milli`, `pd_intercept_milli`
    - `kinetic_resist_bp`, `thermal_resist_bp`, `evasion_bp`, `ew_power_bp`, `ew_resist_bp`, `damage_control_bp`, `fleet_cmd_bp`, `burst_rounds`, `sustained_duty_bp`, `supply_save_bp`
  - 舰队级参数（每战斗日计算一次）：
    - `cmd_bonus_bp = max(s.fleet_cmd_bp).min(1_200)`（旗舰取最高值，绝不叠加！）
    - `fleet_ew_attack_bp = max(s.ew_power_bp).min(2_400)`（取电子战最强舰上限）
    - `fleet_pd_pool_milli = sum(s.pd_intercept_milli * combat_readiness_bp / 10000)`（每轮全舰队共享一次拦截池，优先按比例拦截来袭 `missile_firepower_milli`！）
  - 单舰三通道输出（舰队战与星堡攻城共用统一函数 `compute_ship_weapon_damage_i128`）：
    - 净 EW 压制：`net_ew = max(0, enemy_ew - own_ew_resist)`；若自身 `automation_bp >= 3_500`，`net_ew = net_ew * 16_000 / 10_000`（高自动化舰极怕电子战！）；
    - **动能 (`railgun`)**：高穿甲，但追踪吃目标 `evasion_bp` 全额惩罚，受目标 `kinetic_resist_bp` 减免；
    - **热能 (`laser`)**：无视 `60%` 目标 `evasion_bp`（小船克星！），受目标 `thermal_resist_bp`（如 `ablative_mirror` 壳 `+3500bp`）大幅减免；
    - **导弹 (`missile`)**：经敌方 `fleet_pd_pool_milli` 拦截后，漏网弹头无视 `50%` 闪避、按常规护甲结算；
    - 总有效伤害乘以当轮 `round_duty_bp`（`round <= burst_rounds` 为 `10_000`，否则 `sustained_duty_bp`）及防损管系数 `(10_000 - target.damage_control_bp.min(2_500))`。

### 2.4 Atomic JIT Order Engine (`OrderIntent → QuotePlan → Commit`)
- **唯一报价入口**：`corp_industry::quote_ship_build_jit(world, corp_id, &OrderIntent)`，通过 `POST /api/v2/order.quote` 与 `sc-cli order-quote` 对外暴露；
- **逐行递减国库补贴池**：`remaining_subsidy_budget` 从 `world.ledger.balance(&AccountId::Polity(host_pid))` 起递减，按实得补贴比选国内 vs 国际最便宜渠道；
- **硬禁运绝对生效**：`import_embargo = true` 严禁任何国际采购（无论走私等级）；
- **权威防漂移校验**：计算确定性 `quote_hash`（FNV-1a 64-bit 覆盖 `corp_id / blueprint_id / bp_created_day / yard_scale / contract_id / procurement_channel / component_lines / material_lines / total_days / grand_total_cash_due`）；`StartShipBuild` 收到 `expected_quote_hash` 时重算并全等校验，失配返回 `QuoteStale` 且零副作用！
- **所有四类耗材操作全线 JIT**：`StartShipBuild`、`RunComponentBenchTest`、`UnlockToolingImprovement`、`ServiceNavalOverhaul` 全部调用 `vic3_economy::jit_procure_materials`，彻底消灭“仓库囤货前置条件”！

---

## 3. Staged Implementation & Quantified Acceptance Gates

- **Phase 1 — Rust Core & JIT Settlement (`sc-core`)**:
  - `types.rs`: 7-category `ComponentCategory`, `YardScale`, `AssemblyYardState`, `WorkshopOrderTaskV2`, `CertifiedComponentSnapshotV2`, `ShipOriginV2`, `InstalledComponentSnapV2`, extended `FrozenShipSpecs`, `ShipBuildQuoteV2`, updated/new `SeatCommand` (`ConfigureComponentWorkshop`, `ExpandAssemblyYard`, `CloneBlueprintBlock`, `CancelShipBuild`, updated `StartShipBuild`) + exhaustive `kind_name` / `schema_catalog` / roundtrip tests + `migrate_corp_v23`.
  - `vic3_economy.rs`: Atomic `SettlementPlan` JIT procurement with shared decreasing `remaining_subsidy_budget`, strict non-bypassable `import_embargo`, and re-anchored 7-workshop + 3-yard fixed opex.
  - `corp_science.rs`: 7-category Gen-0 baseline & subtype catalog, immutable `certified_snapshots`, **B6 zero-secret-leak sea-trial fix** + deduplication, JIT bench testing.
  - `corp_industry.rs`: 7-workshop real FIFO queues + retooling cooldown, 3-tier `assembly_yards`, mission-role slot synthesizer (zero `innovation_score_bp` meta bias), `quote_ship_build_jit` with `quote_hash`, atomic `start_ship_build_v2`, `clone_blueprint_block`, `cancel_ship_build` (45% salvage cash only, zero hoarding), `enforce_overdue_contract_defaults_day` (state forfeiture, zero private resale), re-anchored workforce (`~506` Day-0 persons).
  - `military.rs`, `contracts.rs`, `corp_logistics.rs`, `engine.rs`, `ai.rs`: Multi-axis pure-integer combat, synced NPC shipyard durations & 35% Medium/Capital RFQ Advance, JIT overhaul, hard rejection of `MarketTrade(buy)` & `QueueFactory`, JIT-native AI loop.
- **Phase 2 — Server API, `SeatView`, Headless `sc-cli` & 10 Visual Artworks**:
  - `projection.rs`, `sc-server/src/main.rs` (`POST /api/v2/order.quote`), `sc-cli` (`order-quote`, updated renderers for 7 workshops, 3 yards, `ShipOriginV2`).
  - Save, visually inspect, and wire all **10 bespoke artworks** (`workshop_{propulsion,power,structures,habitat,electronics,thermal,ordnance}.jpg` + `yard_{slipway,drydock,megadock}.jpg`) into `web/assets/` & `web/js/corp_art.js`.
- **Phase 3 — Company Web UI & Full Verification Gate (`AGENTS.md §4`)**:
  - Rebuild `web/js/corp_v2_ui.js` & `web/css/corp_v2.css`: 7 visual Component Workshop cards + mode/retool controls, 3 visual Scaled Assembly Yard bays, CAD Blueprint Studio with mission presets + 1-click `Block II` cloning, Live JIT Itemized Quote & Confirm Modal (`quote_hash` locked), Fleet `ShipOriginV2` provenance tags, Read-Only Market & Tariff/Embargo Ticker (zero manual buy-to-hoard controls!).
  - **Acceptance Tests (All Must Pass 100%)**:
    1. `cargo test --workspace` (including new tests: `jit_anti_hoarding_quote_hash_subsidy_embargo_atomicity`, `workshop_queue_bottleneck_retool_and_scaled_yards`, `bespoke_capital_origin_block_lineage_and_zero_secret_leak`, `anti_dominant_meta_pareto_matrix_holds`, updated `two_player_end_to_end`, `zero_cheat_24_month_public_seatview_company_closure`, and `120`-month headless AI stability!).
    2. `cargo build --release -p sc-server -p sc-cli`
    3. `node --check` on all `web/js/*.js`
    4. Live release `sc-server` + `sc-cli` full JIT playthrough (`order-quote` → `configure_component_workshop` → `start_ship_build` → `clone_blueprint_block` → `expand_assembly_yard`) + real `ego-browser` WebSocket live sync & visual screenshot verification of all 10 artworks!
