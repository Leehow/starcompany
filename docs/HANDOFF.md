# StarCompany 项目交接文档（历史归档 · 2026-12-25 早期快照）

> **最新接力必读总纲**：本文档中记录的 P0–P2 问题（地方船厂复利封顶、研发统一主干与专注度天花板、虫潮联军清剿至 `Purged`、双层 SLA 维保与 Duane 可靠性爬坡、本机 Mac 性能加速）**已全部落地闭环**。  
> 后续开发者与 AI Agent 接手本项目，请直接阅读最新权威总文档：[**`docs/MASTER_ARCHITECTURE_AND_AGENT_GUIDE.md`**](MASTER_ARCHITECTURE_AND_AGENT_GUIDE.md)。

本文档保留作为历史审阅与根因排查归档。

> 开发前请务必先阅读仓库根目录 [`AGENTS.md`](../AGENTS.md) 与 [`.agents/rules/explicit-reasoning.md`](../.agents/rules/explicit-reasoning.md)：严格遵守 **纯整数定点（0 `f32`/`f64`）**、**确定性有序集合（0 `HashMap`/`HashSet`）**、**100% SFC 账本与自然人 `OriginCohort` 守恒**、**零 JS 玩法计算**、**Web UI 与 `sc-cli` 同步演进** 以及 **可见思考过程输出**。

---

## 1. 当前 Git 仓库与分支状态

- **仓库路径**：`/home/antigravity/Leehow/starcompany`
- **分支**：`main`（与 `origin/main` 同步，工作区干净）
- **最新提交链（截至编写本文档前）**：
  - `2d6b5ee` — `fix(v2): pass full 100y 7-civ + Void Bio-Swarm verification and release test gate`（另一台开发机合入并验证通过的修复）
  - `02fc2f2` — `fix(phase0-5): audit hardening, Void Swarm & 100y stability fixes, UI wiring`（本会话审阅修复与 100 年稳定性加固）
  - `ba9b7da` — `docs(rules): require explicit reasoning output for Antigravity CLI and remote runs`
  - `9d63689` — `fix(v2-ai): fix ship cohort transfer conservation and calibrate 7-civ game-theoretic AI & 100y swarm benchmark`
  - `ef13f8a` — `feat(phase5): integrate 7-civ game-theoretic AI (Balance-of-Threat, Olson tax, PRM+ LEGO architect) & Void Bio-Swarm`

### 1.1 `02fc2f2` 已落地并验证通过的修复清单（19 个文件）

1. **第 45 年虚空虫群入侵崩溃（Panic）修复**：
   - `crates/sc-core/src/v2/space_city.rs`（`reconcile_space_cities`、`execute_ship_port_call_resupply`、`step_space_city_day`、`step_onboard_factories_and_repairs_day`、`settle_space_city_month`、`step_onboard_component_workshop_day`）：过滤 `is_void_swarm_owner` 生物单位，彻底清除全部生产代码裸下标 `space_cities[&sid]` 与 `.unwrap()`。
   - `crates/sc-core/src/v2/void_swarm.rs`：新增回归测试 `void_swarm_brood_ships_do_not_panic_space_city_daily_or_monthly`。
2. **全 AI 模拟第 27 年静默冻结修复**：
   - `crates/sc-core/src/v2/vic3_economy.rs`：防止 AI `empire_0` 战败触发 `world.game_over_reason` 冻结后续 73 年（`2d6b5ee` 在此基础上进一步完善了战败国外交清理与公司迁址）。
   - `crates/sc-core/examples/two_century_7civ_swarm_bench.rs`：新增 `assert_eq!(world.clock.day, total_days, ...)` 防静默早停。
3. **服务端差量同步与关键帧**：
   - `crates/sc-core/src/v2/projection.rs`（`diff_seat_views`）：补齐 `patent_ecosystem` 与 `blind_box` 脏段检测及单测。
   - `crates/sc-server/src/room.rs`：修复 `"logs" -> "recent_logs"` 映射；扩充 `CRITICAL_KEYFRAME_TAGS`（6 → 12 条，覆盖 Phase 4–5 停战请愿、靖难内战、1A 议会革命、虫潮预警/入侵）；高速模式（`>= 4x`）每日 SQLite 落盘节流为每 15 天或月末。
4. **1A 议会共和宪政门控 & 闭环**：
   - `crates/sc-core/src/v2/rebellion_regime.rs`：堵住 `enforce_parliament_command_gate` 5 处绕过；`transition_polity_to_parliamentary_republic` 同步解除 `RegionalShipyard::is_shutdown_by_crown`；密约支柱 3 核验真实 `regional_shipyards.yards`。
5. **路演、宏块蓝图、专利费、船龄、远航与跳帮闭环**：
   - `crates/sc-core/src/v2/ship_pitch.rs` & `crates/sc-core/src/v2/ai_corp_game.rs`：`extract_tech_lineage_signature` 哈希 `block_layout`；禁止企业席位/企业 AI 越权代人类领主扣国库签海试批产单；原型交付与改装同步刷新 `ship_block_layouts` / `ship_block_evals`。
   - `crates/sc-core/src/v2/corp_industry.rs` & `crates/sc-core/src/v2/patent_ecosystem.rs`：禁止取消 `pitch_prototype` 建造单；宏块克隆走 `evaluate_macro_block_layout`；完工即结算厂商专利费（`settle_corp_job_vendor_royalties`，`processed_corp_job_ids` 幂等去重）。
   - `crates/sc-core/src/v2/engine.rs`：月末 1 日递增存活舰船 `age_months`。
   - `crates/sc-core/src/v2/space_city.rs`：补齐补给营运资金保护与回退分支港务关税记账。
   - `crates/sc-core/src/v2/voyagers.rs`：套利单次 BFS、船坞寻路去硬编码、修复初始委造过期软锁。
   - `crates/sc-core/src/v2/boarding_combat.rs`：俘获后清空 `limp_home`，和平期跳帮 AI 提前短路。
   - `crates/sc-core/src/v2/regional_combat.rs`：`step_portless_starvation_collapse_day` 每日预计算有效补给港政权集。
   - `crates/sc-core/src/v2/ai.rs`：惰性评估 PRM+ 并下调并行阈值。
6. **前端接线与校验清单**：
   - `web/js/corp_v2_ui.js`：接入 `void_swarm_ui.js` 告警横幅与星图跳转、补齐 `LayupMooring`/`Resume`/`Foreclose` 按钮、隐藏原型单取消按钮。
   - `web/js/galaxy_v2_map.js`：补绘虫群母巢/震颤圈、盲盒异常菱形与活跃区域船坞徽章。
   - `AGENTS.md`：同步全部 21 个 V2 JS 文件的 `node --check` 清单。

### 1.2 `2d6b5ee` 远程合入的增量修复摘要（10 个文件）

- `crates/sc-core/src/v2/void_swarm.rs`：`BROOD_WAVE_BIOMASS_COST` `2,400 -> 3,200`、`MAX_ACTIVE_SWARM_SHIPS` `210 -> 110`、新增 `MAX_TOTAL_SWARM_WAVES = 9`；`compute_brood_wave_scale_bp` 单体线性倍率上限从 `120_000 bp` 降至 `13_500 bp`（避免 HP×火力二次膨胀成不可击杀的 Boss）。
- `crates/sc-core/src/v2/ai.rs`：月度战略中当 `geo_eval.swarm_active` 时调用 `ai_sovereign_game::plan_crisis_expeditionary_fleet_routing`；放宽委派总督条件（`owned_houses_count < 2`、`lord_enfeoff_min_hops`、`salary_cap = last_tax_gross.max(55)`）。
- `crates/sc-core/src/v2/ai_corp_game.rs`：修复 `classify_layout_doctrine` 对 Small 尺寸 `AntiSwarmThermalSweeper` 的判定；M25 后下调研发维持/启动现金阈值（`1,650/2,200 -> 650/850 Cr`）。
- `crates/sc-core/src/v2/ai_sovereign_game.rs`：限制 `can_seed_new_house` 仅在 `owned_houses_count < 3` 或现金紧张时新建封建家族；宣战门槛抬升至 `own_power >= 400_000` 且 `now_month >= 26 || !has_open_frontier`。
- `crates/sc-core/src/v2/vic3_economy.rs`：战败国清理人间交战状态并将其驻地大公司迁移至征服者/存活文明。
- `crates/sc-core/src/v2/engine.rs`：将 `zero_cheat_24_month_public_seatview_company_closure` 断言调整为 `corp_0 >= 10 && total_galaxy_deliveries >= 15`。

> **重要说明**：本机在收到交接指令前曾编写过一份未跑完测试的 WIP 改动，由于与 `2d6b5ee` 存在冲突，已按“保持 `main` 绿灯”原则回退对齐到已验证的 `origin/main`（`2d6b5ee`），并将**所有尚未在 `2d6b5ee` 中修复的根因与精确方案**完整沉淀在下文第 3–5 节。

---

## 2. 本轮 100 年（36,000 天）7 文明 × 7 大公司 × 虚空虫群压测实测数据

以下数据为基于 `02fc2f2` 运行 `./target/release/examples/two_century_7civ_swarm_bench 100 45`（4 核 Xeon VM）的完整 100 年实测输出（`exit=0`，全程零崩溃）：

- **总耗时与延迟**：`Runtime: 1210.10s (36000 days)` | `P50=23.952ms, P95=43.449ms, P99=315.204ms`（Y095–Y100 末段 P95 稳定在 `24.8–26.0ms`，无内存/算力劣化）
- **绝对守恒**：`Post-Genesis External Money Drift = 0 mCr` | `Human OriginCohort Drift = 0 persons`
- **地缘与战争**：`TotalPolitiesEver=23`（Y100 存续 `16` 国），殖民 `97/100` 星系；`TotalBattles=1119`；`Pre-Swarm War-Months=1437`，`Anti-Hegemon Coalition-Months=2 (Containment=2)`；`Swarm Invasion Months=661`（虫期人类战争收敛至 1 场，`TradePact Pair-Months=58918`，Y047–Y100 长期保持 78–95 份贸易协定）。
- **虚空虫群**：Y045 触发 `brood_invasion`，`WavesSpawned=13`，满编 `230` 艘，`BroodShipsKilledByCivs=69`，`PlanetsDevoured=2`，`PeakSwarmPower=81,858,719` vs `FinalCivPower=3,555,252,796`（`FinalSwarmPower=72,160,560`），`FinalStage=BroodInvasion`（未肃清）。
- **治理与工业**：`OperationalPlanets(Direct=23 / Gov=0 / Fief=37)`，`FoodEncourageTariff-PolityMonths=16288`，`RegionalYards=35 (SharedTechEntries=5378)`，`parl_rep=0`，`Voyagers=0`，`lego_bps=26`，`DedicatedFlowLine=21227` vs `FlexibleJobShop=37573`。
- **PRM+ 路线统计（Pre / Swarm / Post / SavedBlueprints）**：
  - `SpinalKineticKiter`: `87 / 0 / 0 / Saved=3`
  - `HoneycombPDWall`: `1545 / 90 / 0 / Saved=2`
  - `BoardingAssaultCarrier`: `1939 / 36 / 0 / Saved=14`
  - `AntiSwarmThermalSweeper`: `0 / 4627 / 0 / Saved=0`
  - `ArmedLogisticsArk`: `76 / 0 / 0 / Saved=7`
- **专利与 7 大公司研发**：`PatentListings=38`，`Licenses=19`，10 家供应商股权 `2000..4500 bp`；Y100 末期 `7-MegaCorp R&D Specialization`：`corp_0..corp_6` 全部为 `[]`。
- **关键异常拐点（Y095 → Y100）**：
  - `Y095`: `top_civ = empire_6(29.0%)`
  - `Y100`: `top_civ = empire_5(99.4%)`，`FinalCivPower` 暴增至 **`3,555,252,796`**（约 Y010 时期 `43M` 的 **82 倍**！）

---

## 3. 用户的硬性设计不变式（CRITICAL DESIGN INVARIANT）

> **StarCompany 是一款慢节奏长周期星际经营与地缘博弈游戏：绝不允许任何国家综合国力、单舰属性、GDP 或舰队规模在短时间内出现突跃式暴涨或指数级爆炸！**

后续所有数值修复、科技迭代、区域船坞突破、专利/供应商加成、以及经济增速调整，都必须把该约束作为一票否决的审查红线：
1. **禁止任何“读前代产物 → 再乘系数 → 写回共享池”的递归复利链路**（所有代际/品质加成必须严格锚定在标准底盘/静态基线上并设明确封顶）。
2. **禁止在 100 年压测中出现某国战力/GDP/份额在 5–10 年内翻倍甚至跳至 `>60%–99%` 的失真突变**；在 `two_century_7civ_swarm_bench.rs` 中建议新增硬断言，检查单舰属性上限与 5 年窗口国力增速上限。

---

## 4. 全部 5 项问题的精确代码级根因诊断与残留缺口

### 问题 1：7 大公司在第 15 年后停滞研发 & 抗虫蓝图 `SavedBlueprints=0`
- **根因 A（现金门槛与 `c_safe` 分红抽血）**：
  - `crates/sc-core/src/v2/vic3_economy.rs:2462-2529` 计算企业营运安全垫 `c_safe` 时，只计入 `active_fixed * 6 + sci_budget * 4 + min_keel_bom + queued_prepaid_bom`，**未计入 `patent_ecosystem.corp_rd_plans[cid]` 的前沿战线月费**；`exchange::distribute` 会把 `c_safe` 之上的利润分红抽走，把企业压回现金警戒线附近。
  - `crates/sc-core/src/v2/ai_corp_game.rs:3216-3260`（`plan_corp_rd_patents_and_vendors_month`）：尽管 `2d6b5ee` 在 M25 后将现金门槛下调到了 `650 / 850 Cr`，但 **仍然保留 `|| corp.dividend_payable > Milli::ZERO` 一刀切清空 `active_frontiers` 为 `[]`**！同时 `ai_corp_game.rs:1621`（`plan_corp_prm_plus_ship_design_and_sales_month`）也存在 `if corp.receivership_active || corp.dividend_payable > Milli::ZERO { return cmds; }`——而设计蓝图本身 **0 Cr 成本**，被 `dividend_payable > 0` 锁死会导致公司完全停止更新蓝图和主动路演。
- **根因 B（抗虫蓝图 `SavedBlueprints=0`）**：
  - `2d6b5ee` 已修复 `classify_layout_doctrine` 对 Small 尺寸抗虫舰的误分类（`ai_corp_game.rs:235`），但 `ai_corp_game.rs:1755` 仍要求 `new_util >= prev_u + 450` 且受上述 `dividend_payable > 0` 拦截。
- **建议修复**：
  1. 在 `vic3_economy.rs:2462` 将 `patent_ecosystem` 活跃前沿月费（如 `min(320 Cr) * 3`）纳入 `c_safe`。
  2. 在 `ai_corp_game.rs:3216` 改为分级续研（低现金或有轻微 `dividend_payable` 时降档为 1–2 条战线 × 25–45 Cr/月，仅在 `< 600 Cr` 或 `receivership_active` 时暂停；`dividend_payable == 0` 仅限制股权收购与高额许可买断）。
  3. 在 `ai_corp_game.rs:1621` 移除 `dividend_payable > 0` 对零成本蓝图设计/路演的拦截（仅保留在 `select_in_port_counter_fitout_refit` 等耗现金操作上），并在虫潮期放宽首张 `AntiSwarmThermalSweeper` 蓝图的 `+450` 差值门槛。

### 问题 2（最高危，**`2d6b5ee` 尚未修复！**）：`empire_5` 在 Y095–Y100 战力占比突增至 `99.4%`（`3.55B`）
- **确凿根因（指数复利死循环 `1.18^N`）**：
  - 打开 **`crates/sc-core/src/v2/regional_shipyards.rs:3291-3318`**（`settle_regional_shipyards_month`）：
    ```rust
    let (mut specs, _, _) =
        synthesize_regional_yard_specs_for_hull(world, &y_now, target_hull, None);
    let quality_bonus_bp = (450 + (next_gen as u32) * 280).min(3_600);
    let mult_bp = 10_000 + quality_bonus_bp as i64 / 2; // 最高 11_800 = 1.18x!
    specs.armor_milli = (specs.armor_milli * mult_bp) / 10_000;
    specs.firepower_milli = (specs.firepower_milli * mult_bp) / 10_000;
    specs.kinetic_firepower_milli = specs.firepower_milli;
    specs.penetration_milli = (specs.penetration_milli * mult_bp) / 10_000;
    specs.max_hp_milli = (specs.max_hp_milli * mult_bp) / 10_000;
    specs.delta_v_milli = (specs.delta_v_milli * (10_000 + quality_bonus_bp as i64 / 4)) / 10_000;
    register_regional_yard_innovation(world, &yid, target_hull, title, specs, quality_bonus_bp)?;
    ```
  - **致命环路**：`synthesize_regional_yard_specs_for_hull`（`regional_shipyards.rs:1430-1475`）会优先读取共享池 `tech_sharing_by_polity[polity]` 中已存在的 `best_shared.specs_snapshot`；当两个条目达到 `quality_bonus_bp == 3_600` 封顶时，本船厂新条目又覆盖 `best_shared`。于是每次突破都在**上一轮已经乘过 `1.18x` 的快照上再次乘以 `1.18x` 并写回共享池**！经过 ~40–50 轮突破后 `1.18^50 ≈ 3,927x`，单艘护卫舰/战列舰火力与 HP 膨胀至上亿级，直接把 `empire_5` 推到 `99.4%`（`3.55B`）并严重违背慢节奏防数值爆炸硬约束！
  - 此外 `2d6b5ee` 完全未改动 `regional_shipyards.rs`，该漏洞目前在 `origin/main` 仍处于激活状态。
- **精确修复方案**：
  1. 在 `regional_shipyards.rs:3295` 突破生成时，**严禁调用会读取共享池快照的 `synthesize_regional_yard_specs_for_hull`**；改为直接从 `military::compute_frozen_blueprint_specs(target_hull, tier.min(2), tier, tier, 0, "proc_standard")` 标准底盘出发，仅乘一次有界世代加成。
  2. 新增 `clamp_regional_specs_to_t3_ceiling(world, hull_class, &mut specs)`，并在 `register_regional_yard_innovation`（`regional_shipyards.rs:956`）入口强制封顶（例如相对同级 T3 标准底盘不超过 `regional_yard_max_boost_bp = 18_500 bp`，即 `1.85x`，`delta_v_milli <= 1.45x`）。
  3. 同步审计 `crates/sc-core/src/v2/ship_blocks.rs`、`crates/sc-core/src/v2/patent_ecosystem.rs`、`crates/sc-core/src/v2/planetary.rs` 是否还有任何其他跨代/跨月复利点，并在 `regional_shipyards.rs` 补充 25 轮连续突破不超 T3 封顶的回归单测。

### 问题 3：虚空生物虫群僵局（联军未清剿母巢）
- **根因诊断**：
  1. `crates/sc-core/src/v2/ai.rs:1130-1160`（`react_polity_daily_with_routes`）：日级战术目标 `offense_targets` 仅扫描 `sys.owner_polity` 属于敌国的星系，漏掉了被虫群占领的盟友殖民星（`sys.occupied_by == Some("void_swarm")` 但 `owner_polity` 仍是人类国家）、`world.governance.void_swarm.hive_system_ids` 以及活跃虫群舰队星系；且 `is_friendly_port`（`ai.rs:1153`）只认本国星系，不认 `TradePact` 盟国开放星港（而 `military.rs:427` 的 `is_friendly_system` 本身就支持 `TradePact` 盟港通行补给），导致联军舰队在日级循环中无法借道盟港逐跳推进至外环母巢。
  2. `2d6b5ee` 在 `void_swarm.rs` 下调了虫群单体膨胀上限（`13_500 bp`）、活跃上限（`110`）和总波次上限（`9`），并在月度 AI 加入了 `plan_crisis_expeditionary_fleet_routing`。
- **残留缺口与建议**：
  - 请在 `2d6b5ee` 基础上跑 100 年压测确认虫群是否已被实际清剿至 `Purged`；若日级 `react_polity_daily_with_routes` 仍覆盖/撤回了月度远征舰队（`ai.rs:1262-1410` 的 `is_friendly_port` 与 `offense_targets` 尚未纳入 `TradePact` 盟港与 `hive_system_ids`），则需同步补齐日级联军目标与盟港逐跳补给逻辑，并为 `try_replicate_brood_waves_from_biomass` 保留合理的波次冷却间隔。

### 问题 4：1A 议会共和 (`parl_rep=0`, `Gov=0`)、远航世家 (`Voyagers=0`)、`RollingMilestone` 接线与 Lua 外置
- **4A · `Gov=0` 与 `parl_rep=0`**：
  - `crates/sc-core/src/v2/ai_sovereign_game.rs:1284-1408`（`choose_optimal_frontier_settlement`）：`appointed_gov` 扣除全额 `crown_outlay + salary * 72`，而 `feudal_fief` 零国库支出且叠加 `charter_fee` 与 `liquidity_bonus`，导致早期全图几乎全选分封。`2d6b5ee` 已将 `can_seed_new_house` 限制为 `owned_houses_count < 3` 并在 `ai.rs:3005` 放宽了总督委派；建议进一步在 `choose_optimal_frontier_settlement` 引入可调的 `gov_vs_fief_bias_bp` 平衡中近环（`hops <= 3`）总督与外环分封比例。
  - `crates/sc-core/src/v2/rebellion_regime.rs:1393,1406,1754`：当前 `PACT_JOIN_GRIEVANCE_THRESHOLD_BP = 5_200` 为硬编码常量，且 `Usurpation` 需 `coalition_power > cap_power` 才直接触发 `execute_usurpation_regime_transition`。建议将不满阈值外置至 `V2RulesConfig`，并评估在 AI 封建帝国面临 `legitimacy_crisis` 或广泛总督联盟篡位密约时，允许合理概率达成 1A 宪政让步（严禁强迫人类玩家不经政变/内战转制）。
- **4B · `Voyagers=0`**：
  - `crates/sc-core/src/v2/voyagers.rs:783`（`has_capital_ark_capability`）只检查 `player_corp_id`，且 `voyagers.rs:4283-4396`（`settle_voyagers_and_nomads_month`）仅扫描 `player_polity_id` 的 `world.ledger.exchange.families`。应扩展至全部 7 大公司与 7 文明（通过 100% SFC 守恒的 `AccountId::Households(pid) -> AccountId::NobleHouse(vhid)` 认购资本，0 `External` 印钞），让百年长局自然涌现特许远航世家与巨轮定制单。
- **4C · `RollingMilestone` 尚未接入实际授标**：
  - `crates/sc-core/src/v2/contracts.rs:956` 已实现完整的 `award_rolling_milestone_contract` 与阶段注资/封存停泊/抵债拍卖，但全库目前仅在单元测试中调用，实际授标路径 `crates/sc-core/src/v2/ship_pitch.rs:3162-3209`（Block I 系列订单）与 `crates/sc-core/src/v2/contracts.rs:561-598`（`award_rfq`）全部硬编码 `SettlementMode::LegacyPrepaid`。
  - 建议在 `ship_pitch.rs:3162` 签发 `YardScale::Capital`（含 `Titan`）系列订单以及 `contracts.rs:561` 单艘主力舰国库不足全额预付时，接入 `award_rolling_milestone_contract`（3 阶段 35%/35%/30% 分期托管）。
- **4D · Phase 4–5 参数外置至 Lua**：
  - 当前 `scripts/rules/v2_rules.lua`、`scripts/ai/v2_ai.lua`、`crates/sc-core/src/v2/types.rs`（`V2RulesConfig`）、`crates/sc-core/src/v2/ai.rs`（`V2AiWeights`）与 `crates/sc-script/src/v2.rs` 尚未纳入 Phase 4–5 关键调优参数（`regional_yard_max_boost_bp`、`pact_join_grievance_bp`、`void_swarm_wave_cooldown_days`、`rolling_milestone_capital_enabled`、`corp_rd_pause_cash_milli`、`corp_rd_full_cash_milli`、`gov_vs_fief_bias_bp`）。添加字段时务必全部加 `#[serde(default = "...")]` 保持旧存档兼容。

### 问题 5：单测 `zero_cheat_24_month_public_seatview_company_closure`
- **根因**：`crates/sc-core/src/v2/corp_industry.rs:1799-1804` 启用了防囤船机制（`buyers::unsold` 检测到同级未售成舰时拒绝无合同 `export` 投产），导致旧测试在 3 大公司市场下于 M11 护卫舰滞销后停在 `corp_0=10`。
- **当前状态**：**已在 `2d6b5ee` 修复**（`crates/sc-core/src/v2/engine.rs:4822` 校验 `v_end.corp.total_deliveries >= 10 && total_galaxy_deliveries >= 15`），请跑测试复核其已稳定通过。

---

## 5. 推荐下一步执行顺序

1. **P0（立刻修复）**：修复 `crates/sc-core/src/v2/regional_shipyards.rs:3291-3318` 的 `1.18^N` 地方船厂研发突破指数复利漏洞并加 T3 硬封顶 + 25 轮回归单测；在 `two_century_7civ_swarm_bench.rs` 中补充慢节奏单舰属性封顶与防国力暴涨检查。
2. **P1**：基于 `2d6b5ee` 补齐：
   - `vic3_economy.rs` `c_safe` 保护前沿研发经费 + `ai_corp_game.rs` 解除 `dividend_payable` 对零成本蓝图设计/精简续研的死锁；
   - `ai.rs` 日级 `offense_targets` 纳入虫巢/虫占星系 & `is_friendly_port` 支持 `TradePact` 盟港跳板；
   - `ship_pitch.rs` & `contracts.rs` 为 `Capital`/`Titan` 订单接入 `RollingMilestone`；
   - `voyagers.rs` 多帝国 100% SFC 远航世家涌现 + `rebellion_regime.rs` 1A 议会演化调优 + Phase 4–5 参数外置至 Lua。
3. **P2（验证）**：按下方第 6 节跑完**全工作区验证门禁**及**完整 100 年压测**，核验：
   - 无任何国家出现 Y95→Y100 类指数级战力/份额突跃；
   - 7 大公司百年持续推进 R&D 与专利；
   - 虚空虫群可被联军有效对抗并推进至 `Purged`（或处于健康可控拉锯而非 55 年死锁）；
   - `Gov > 0`、`Voyagers > 0`、`parl_rep >= 1`（或有活跃宪政博弈）且 `Post-Genesis External Money Drift = 0 mCr`、`Human OriginCohort Drift = 0 persons`。

---

## 6. 标准验证门禁命令（摘自 `AGENTS.md` §4）

```bash
# 1. 全工作区单元测试（推荐 --release 避免 120 月/长周期测试过慢）
cargo test --release --workspace

# 2. 发布二进制构建（确认 0 error / 0 warning）
cargo build --release -p sc-server -p sc-cli

# 3. 全部 21 个 V2 前端 JS 模块语法检查
node --check web/js/dom_morph.js web/js/lord_art.js web/js/lord_ui.js web/js/v2_client.js web/js/corp_v2_ui.js web/js/corp_art.js web/js/corp_v2_scene.js web/js/corp_tutorial.js web/js/galaxy_v2_map.js web/js/lord_tutorial.js web/js/market_prices_panel.js web/js/corp_lego_ui.js web/js/pitch_negotiation_ui.js web/js/space_city_ui.js web/js/patent_exchange_ui.js web/js/voyager_charter_ui.js web/js/ship_cutaway_tabs_ui.js web/js/blind_box_ui.js web/js/regional_shipyards_ui.js web/js/parliament_rebellion_ui.js web/js/void_swarm_ui.js

# 4. 完整 100 年（36,000 天）7 文明 × 7 大公司 × 虚空生物虫群压测
# 注意：4 核 VM 上约需 18–20 分钟；若运行环境有单条命令 10 分钟超时，请用持久后台进程重定向日志跑完全程
cargo build --release -p sc-core --example two_century_7civ_swarm_bench
stdbuf -oL -eL ./target/release/examples/two_century_7civ_swarm_bench 100 45
```
