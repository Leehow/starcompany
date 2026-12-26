# Party A Blind Adversarial Red-Team Review of `04_merged_design_v1.md`

## 1. 总体结论

**Verdict: `REVISE_BEFORE_IMPLEMENT`**

`04_merged_design_v1.md` 的系统主干高度自洽且准确抓住了三大核心痛点，但在落盘前的深层反例推演中，存在 **4 个 `BLOCKER` 级** 和 **4 个 `MAJOR` 级** 的真实工程/规则漏洞——最致命的是 **`ForceLot` 与现有 `ship_cohorts` / `ship_ground_slices` 的双真相账本撕裂**、**野生阵营俘虏滞留与原籍国灭亡时的人口漏算**、**空有制空权却无法在 `VoidSwarm` / 多星系和谈中干净结算的边界冲突**，以及**己方跳帮自动 15% 降伤被恶意用来“1 兵锁敌炮火”或导致己方主力舰队打不死敌舰的机制漏洞**。必须全部闭合后再动一行代码。

---

## 2. 分级缺陷清单 (`BLOCKER` / `MAJOR` / `MINOR`)

### [A-B1] `BLOCKER` — `ForceLot` 独立表与现有 `ship_cohorts` / `ship_ground_slices` / `planet_forces` 构成双真相源（Dual-Source-of-Truth Desync）
- **Target Section**: §2.2 (`force_transfer.rs`) & §3.2 (`ForceLotLocation`)
- **Failure Trace**:
  1. 现有代码库已有 3 套正在运行的持久化人口载体：`world.assets.ship_cohorts`（含 `NavalCrew / Marine / Civilian / Passenger / Prisoner`）、`world.governance.ground_warfare.ship_ground_slices`（登舰陆军各兵种）和 `world.governance.ground_warfare.planet_forces`（行星常备军与正在登陆的 `active_campaigns`），且全仓 `ship_cohorts.rs`、`space_city.rs`、`military.rs`、`ground_warfare.rs`、`voyagers.rs` 数十处代码都直接读写这三张表！
  2. 如果再新建一张独立的 `ForceLot` 全量镜像表，只要任何既有路径（如舰船退役拆解、海战沉船、贵族殖民抽员、`EmbarkGroundForces`）只改了旧表没改 `ForceLot`，立刻发生双表撕裂与 `OriginCohort` 守恒炸毁！
- **Concrete Fix**:
  - **坚决不做镜像全量 `ForceLot` 表！** `force_transfer.rs` 必须是**无状态事务调度器 + 仅托管“离舰在途/在敌舰内”的增量切片**：
    - 在舰兵力唯一真相源仍为 `ship_cohorts` + `ship_ground_slices`；
    - 在星兵力唯一真相源仍为 `planet_forces` + `active_campaigns`；
    - 仅在 `ShipBoardingCampaign` 上保存两个增量切片：`pending_waves: Vec<BoardingWaveTransit>`（含真实 `Vec<GroundUnitSlice>`，其中每个 `GroundUnitSlice` 已自带 `(origin_planet, unit_kind, heads)`！）和 `attacker_interior_slices: Vec<GroundUnitSlice>`（加上对应的 `attacker_interior_cohorts` 供 `NavalCrew` 临时登舰队）；
    - `force_transfer.rs` 通过单次原子事务直接从 `ship_ground_slices`/`ship_cohorts` **扣减并移交**到 `pending_waves`（扣除那一刻原舰立刻少掉对应人数，**天然彻底杜绝同批兵同时登星和增援**，零额外 `LotId` 版本表、零双真相源！）；
    - `reconcile_or_migrate_ship_cohorts` 与 `verify_ship_cohort_conservation` 只需额外把 `active_boardings[*].pending_waves` 和 `active_boardings[*].attacker_interior_slices` 加进 `assigned_ship_persons` 核算总和即可！

### [A-B2] `BLOCKER` — 野生阵营夺取人类战舰后的 `wild_prisoner_custody` 在目标舰被击沉/原政权灭亡时发生人口幽灵泄漏
- **Target Section**: §3.1 (`A4` Wild Captures Human) & §3.2 (`PrisonerCustody`)
- **Failure Trace**:
  1. 铁牙战帮在 Y018 跳帮夺取了 `empire_2` 一艘载有 `18,000` 名人类船员与平民的中型巡洋舰，`18,000` 人转入 `wild_prisoner_custody`。
  2. Y025 `empire_2` 在人族内战中灭亡或该铁牙改装舰在深空战斗中被 `VoidSwarm` 击沉；此时 `military.rs` 销毁该船只检查 `ship.owner == OwnerId::Polity("ironfang_holds")`，由于铁牙 `uses_human_population == false`，常规沉船逻辑可能直接跳过 `ship_cohorts` 清理，导致那 `18,000` 名人类永久挂死在原籍星球的 `assigned_ship_persons` 上，触发 `Human OriginCohort Drift != 0`！
- **Concrete Fix**:
  - **严格禁止把人类自然人挂在非人类阵营船只上长达数十年！** 野生阵营（铁牙/织星/硅枢/裂隙）跳帮攻陷人类船只时，执行原子结算：
    1. 幸存人类船员与平民优先通过逃生舱/同星系友舰疏散，**直接在结算当刻按 `origin_planet` 扣除战斗伤亡后，将全部幸存者原地遣返归还至各 `origin_planet` 的 `PlanetPopPool`（从 `assigned_ship_persons` 原子归零并还给本地空闲人口池）**，同时按 `15%` 撤离失踪率记录为真实战损；
    2. 如此被夺船只变为 100% 干净的非人类 `Scrap Warhulk`（`ship_cohorts` 为空、`assigned_ship_persons` 占用为 `0`），无论它在 50 年后被虫潮炸毁、被铁牙内讧拆解还是被人类反夺，**永无可能产生 1 个人的 `OriginCohort` 泄漏**！

### [A-B3] `BLOCKER` — 强制陆军登星打破 `VoidSwarm` 吞星/清剿与现有多国战争结束判定
- **Target Section**: §3.3 (`occupation.rs::derive_occupation`)
- **Failure Trace**:
  1. `VoidSwarm`（噬星虫潮）是无陆军菜单的生物舰队（`void_swarm.rs` 靠舰队围星吞噬生物质并置 `occupied_by = Some("void_swarm")`，人类舰队清光虫巢舰队收复星系）。如果 `occupation.rs` 把虫潮也套进“必须派陆军登星才能改 `sys.occupied_by`”，会直接把已跑通的 Y045 虫潮三幕摧毁或让人类舰队清光虫舰后永远收复不了虫占星系！
  2. 另外，如果某个人类国家所有运营星球都还没被陆战攻陷，但 AI 舰队把敌方全舰队和首都星港打爆后，如果 `ai_sovereign_game.rs` 的和谈/战分逻辑仍只看 `occupied_by` 且未识别 `orbital_control_by` 或 `InvasionTask` 进行中，AI 会在陆军还在路上时就提前签白和平退兵，导致 `CompletedPlanetaryInvasions` 依然极低！
- **Concrete Fix**:
  - 在 `occupation.rs::derive_occupation` 中明确隔离 `VOID_SWARM_POLITY_ID`：`void_swarm` 沿用现有太空吞星与清光虫舰立即解放逻辑（绝不破坏已验证的 Y045–Y090 虫潮闭环！）。
  - 在 `ai_sovereign_game.rs` 的和谈判定中加入 **“活跃登陆战役/锁定两栖任务保护期”**：只要一方对敌方存在活跃 `active_campaigns` 或处于 `Transit/SuppressOrbit/Land` 阶段的 `InvasionTask`（且耗时未超 90 天），不提前签白和平，等登陆结果落地后再结算和约！

### [A-B4] `BLOCKER` — 己方跳帮自动将全舰队对目标舰的炮击伤害压至 15%，存在“1 队炮灰永久免死金牌”漏洞与压测拖死风险
- **Target Section**: §3.1 (`A3` Friendly-Fire Auto-Suppression)
- **Failure Trace**:
  1. 攻方派 1 艘护卫舰往敌方满血泰坦扔了 100 名水兵发起跳帮（预计 2 天后全灭），结果攻方 30 艘主力舰的炮火自动全部降为 15% 伤害，相当于免费给敌方泰坦套了 85% 减伤盾，敌方泰坦反而借机满火输出把攻方主力舰队全打爆！
  2. 更糟的是，在 100 年压测里如果 AI 频繁在海战第 2 天就对敌舰发起跳帮，所有己方战舰瞬间只打 15% 伤害，海战时间拉长 4–5 倍，拖垮整场战局与日跳性能！
- **Concrete Fix**:
  - **改为按外部进攻方案决定是否压制留船，而非全局强锁 15%**：
    - 仅当攻方在舰实兵 `>= 500` 人**且**占领进度 `>= 15%`（真正进入夺舰轨道），或者玩家/AI 显式选择 `SuppressAndDock`（保船压制模式）时，攻方才将对目标舰的船体毁伤降至 `35%`（同时对目标外挂 PD/引擎造成 `1.8x` 压制，且**目标舰一旦被攻方夺下 `EngineRoom` 或陷入 `Interior` 激战，自身对外主炮火力也同步衰减 `-35%` 到 `-60%`**，避免敌舰一边被几万人在舱内砍杀一边像没事一样 100% 满火齐射！）；
    - 当攻方选择 `ShuttleSwarm` / `BreachPodPiercer` 或在舰突击队规模较小（`< 500` 人）时，常规炮战照常保持 `75%` 火力（附带少量对在舰攻防双方的震荡附带伤亡），绝不会把主力舰队自己锁死！

---

### [A-M1] `MAJOR` — 外部增援只允许“同星系未跃迁舰队”还不够，应明确“新抵达舰队当天即可响应”的每日顺序与 AI 主动派援调度
- **Target Section**: §2.1 & §3.1 (`A3`)
- **Failure Trace**:
  - 一艘大型主力舰在 `sys_A` 被跳帮，友军救援舰队此时在邻近 1 跳的 `sys_B`。如果 AI 只看“已在 `sys_A` 的船”而不从 `1–2` 跳内调援军赶来 `sys_A`，玩家和压测里几乎看不到“外部援军跃迁赶来增援打翻盘”的史诗名场面。
- **Concrete Fix**:
  - 当 `ShipBoardingCampaign` 在大型/泰坦舰上开启且持续超过 1 天（或守方发出 `RequestBoardingSupport` 求救信标），日级事件 `BoardingDistress` 直接触发 `ai::react_daily`：检查 **1–2 跳内**最近一支空闲且带陆战队/突击艇的友军舰队，立即令其向 `camp.system_id` 跃迁驰援！抵达当日（`military::step_military_day` 完成移动后，同日紧接着进入 `boarding_combat::step_boarding_combat_day`）立刻自动触发 `DispatchBoardingWave` 投入反跳帮救援！

### [A-M2] `MAJOR` — `TriggerBoardingEmergency::ScuttleCharge` 自毁引信对 AI 行为和 100 年经济/夺舰指标的破坏
- **Target Section**: §3.1 (`A4`)
- **Failure Trace**:
  - 如果守方 AI 在每次快被夺舰时都无脑点 `ScuttleCharge`，那么 100 年里几乎永远抓不到完好敌舰（`intact hull captures >= 5` 门禁直接失败），玩家辛苦打 10 天跳帮也每次都被 AI 炸船恶心到。
- **Concrete Fix**:
  - 严格限定 `ScuttleCharge` 触发条件：
    1. 需要守方仍控制至少 1 个 `CitadelBridge` 或 `EnergyPool` 格（被攻方抢完就无法起爆）；
    2. 引信需 `3` 天（攻方有充分窗口直扑舰桥解除引信）；
    3. AI 仅在极罕见情况触发（如泰坦旗舰或持有本国最高代际 `Gen.5+` 机密蓝图、且 `war_support >= 80%` 的死战体制下 `<= 20%` 概率触发），普通巡洋/战列舰绝不无脑自毁！

### [A-M3] `MAJOR` — `Silicant` 遗物圣战触发条件在低科技种子下可能 Y060 前永不触发，且 4 大野生阵营缺乏在 100 年基准脚本里的分阵营量化遥测输出
- **Target Section**: §3.4 (`D1`) & §6 (Phase 3)
- **Failure Trace**:
  - 某些随机种子中中小国巨企到 Y045 才刚摸到 `Gen.3`，若 `Silicant` 死卡 `Gen.4+`，可能在前半个世纪永远零圣战；而且当前 `two_century_7civ_swarm_bench.rs` 输出只打印 `ships/stock/raids/contracts/purged`，看不到跳帮总数、外部增援波数、夺舰数、四家各自远征次数和占领星数！
- **Concrete Fix**:
  - `Silicant` 触发采用双轨条件：`任意巨企达 Gen.4+` **OR** `任意人类政权拥有 >= 2 颗火山/荒岩/高品矿星且到 Y26+ 仍未签技贸协定`（保底触发窗口确保每局都能看到机械铸炉军团出手，但有签协定即可和平规避！）；
  - 同步升级 `two_century_7civ_swarm_bench.rs` 汇总输出，直接打印 `Boarding(campaigns / multi_deck / ext_reinf_att / ext_reinf_def / mid_battle_arrivals / captures)`、`Ground(invasions / wild_purges / branches_used)` 和四家野生阵营各自的 `(crusades / wild_planets_captured / raids / contracts / purged)`。

### [A-M4] `MAJOR` — 抽真空放气阀（`VentFrontline`）缺少对船壳完整性与平民撤离的平衡，可能导致无脑常驻抽真空
- **Target Section**: §3.1 (`A4`)
- **Failure Trace**:
  - 如果只要守军全装 `GenePaladin` / `VoidRanger` 就可每 8 天无限抽真空清场，所有普通步兵和破壁突击队在跳帮里都会瞬间报废。
- **Concrete Fix**:
  - 抽真空强制要求目标格为非深核格、且抽真空后该格**自动失能 10 天（无法发电/散热/生产/医疗/提供兵营加成）**、同时消耗目标舰 **5% 剩余补给（重加压耗气）** 并使相邻未密封格承受 `-10%` 士气冲击；冷却设为 `12` 天，且攻方 `BreachAssault` 兵种升级自带**应急气密甲（仅受一半真空惩罚 `-20%` / `2%/日`）**，保留兵种定位梯度而非一刀切秒杀！

---

## 3. 过度设计与多方拼盘裁剪审计

1. **砍掉独立镜像 `ForceLot` 持久化全表与 `LotId` 版本号系统**：改为无状态事务引擎 `force_transfer.rs` 直接操作现有 `ship_ground_slices` / `ship_cohorts` / `planet_forces` + `ShipBoardingCampaign` 上的增量切片，代码量减半、零双真相源风险、零迁移成本！
2. **砍掉新增 `NegotiateWildTribute` 独立 `SeatCommand`**：现有 `SeatCommand::InteractWildFaction { faction_id, action, target_polity_id }` 已经完整支持 `redirect_tribute` / `relic_forge_exchange` / `trade_charts` / `hire_escort` / `declare_crusade`！只需在 `action` 中加一个 `"relic_tribute_truce"` 分支即可，避免命令目录膨胀！
3. **砍掉 `BoardingWaveTransit` 多天复杂排队状态机**：接驳仅需 `1` 日到达（同星系穿梭机航程），简化为 `pending_waves` 队列次日（或当日抵达即刻）结算，避免多日状态泄漏。

---

## 4. 证据与实现盲区

1. **`military.rs` 现有测试依赖检查**：`default_defender_goal_blocks_auto_annexation_on_peace` 等既有单测直接手设 `sys.occupied_by = Some(...)`，必须确保 `occupation.rs` 只在发生战斗/登星/星系易主事件时重派生脏星系，不要每回合盲覆盖手工构造测试态，同时逐项检查所有测试拆星港占领的旧测试。
2. **3D 跳帮前线遇上 `LegacyTopologyV1` 无 `ServiceTrunk` 的旧舰**：必须显式保证 `BoardingGraph` 在旧舰上连通所有格（无孤岛），避免某些旧舰桥永远走不到导致跳帮卡死。
3. **非人类野生阵营的舰船上没有人类 `NavalCrew`**：`boarding_combat.rs` 计算守军与攻方战力时，必须对非人类船只读取 `wild_factions::wild_ship_garrison_units(kind, hull_class)` 作为固定非人类舰内守军，绝不能看到 `crew_assigned == 0` 就判定空船 1 天秒夺！

---

## 5. 最值得保护的核心设计 (Top 3)

1. **统一“武装投送兵力稀缺”大循环**：把巨舰跳帮增援、行星强制登星、野生据点清剿绑定在同一池陆战队/基因禁卫上，让每一次调兵都成为有重量的战略抉择。
2. **三维多甲板 60 格 `u64` / 94 面 `u128` 零分配跳帮图 + 同星系双向外援（含跨波余数防拆波与共享 PD 分摊）**：既完美复用刚落地的三维多甲板造船与 `ship_deck_svg.js`，又严格守住 `0.897 ms/day` 增量性能红线。
3. **四大野生阵营各自迥异的非对称入侵语法 + `wild_occupation_by` 零人口漂移占星 + 2 席并发 `CrisisDirector`**：真正把宇宙做热闹（绿皮大远征、混沌腐化内战、机械教遗物圣战、灵族限额斩首 + 噬星虫潮），同时守住 Y045 人类存续与 100% SFC/人口守恒。
