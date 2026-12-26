# Party A Blind First-Principles Design (`01_draft_party_a.md`): Asymmetric Non-Human & Living Bio-Ship Interior Architectures

> **Author**: Party A (Host Agent, blind draft written prior to viewing Codex output)
> **Grounded Commit**: `7e85b0198811c3867652d0dfa81696191580526d`

---

## 1. 核心论点与边界裁剪

### 核心设计论点（Data-Driven Asymmetric Interior Traits over ONE Unified 3D Kernel）
非人类舰船要产生真正的“新鲜感与差异化”，绝不是给人类舱室换个贴图和名字，而是让**每类异质舰船改写 1–2 条跳帮战的核心物理假设**，同时全部复用同一套零漂移 `BoardingGraph + effective_defense() + force_transfer` 内核：
1. **铁牙孢子战帮 (`IronfangShantyHulk`) — 改写「结构对称性与电力依赖」**：每艘船按 `ship_id` 确定性随机焊接成不对称废土窝棚迷宫（削弱跨舰通用 `ClassIntel`），土制铆钉炮巢**完全不依赖电力**（断电不熄火，逼迫工兵硬拆），底舱菌槽持续现场长出新暴徒，斩首酋长铁王座直接触发窝里斗瞬间瓦解。
2. **织星古舟遗裔 (`StarweaveCrystalArk`) — 改写「相邻格机动与魂火守恒」**：晶骨光棱节点允许守军在不断电时执行合法 **2 跳折光穿插**；魂火圣殿提供意志护盾但一旦告急即主动触发魂火回迁保人；不可夺舰，主打破袭夺星图密钥与永久削减不可再生 `18,000` 魂火。
3. **硅枢铸炉修会 (`SilicantVacuumForge`) — 改写「大气环境与自动运维」**：**全舰 Day-0 永久硬真空 + 高温辐射**（把 `ExoHazmatRanger` 推成绝对主角），自动义体铸炉持续修复哨戒塔并组装义体增援，应急处置为「超热钠冷泄放」；攻克/破袭古纪元蓝图圣柜可带回跨代材料/工艺科研样本。
4. **裂隙熵蚀战团 (`InversewakeRiftCathedral`) — 改写「图拓扑稳定性与信息持久化」**：每 3 日按确定性哈希折叠重排 1 条廊道连通边（非欧几何迷宫，始终保证图连通），恐惧灵气与迷雾回潮压制非免疫部队（把 `GenePaladin` 推成绝对主角），阵亡者向熵蚀祭坛反哺幽影增援；严禁直接列装，战后二选一「圣火焚毁 / 封印采样」。
5. **深空噬星虫潮 (`VoidSwarmBioLeviathan`) — 改写「舰船=死物」为「活体解剖与免疫对抗」**：仅对中/大型生物舰（`Cruiser` 酸蚀喷吐巨虫 2 层 18 格、`Battleship` 噬星母巢巨兽 3 层 36 格）开放高风险特种钻体突袭；**无传统驻军兵营，由活体免疫腺按侵入天数逐级分泌溶蚀白胞虫群与骨刃抗体猎手沿血管动脉围剿**；**破口 2 日无人把守自动愈合封死撤离路**；严格 `can_capture_hull = false`，专注 **`BioExcision`（切器官大幅推进 `WeaknessAutopsy`）** 与 **`NeuralKill`（深核主神经节内爆秒杀巨兽）**。

### 明确边界裁剪（主动拒绝做什么以守住 `<= 420s` 性能与零债务）
- **拒绝 5 套独立跳帮引擎**：全部 5 种异质机制均收敛为 `BoardingGraph` 的 `u64` 特质掩码 + `effective_defense()` 的防御种类分支 + `advance_single_boarding_campaign_day` 中的 4 个轻量钩子（`O(active_boardings)`，静默日严格 `0` 额外开销）。
- **拒绝新增复杂 `SeatCommand`**：全部新玩法 100% 复用现有 `LaunchMarineBoardingAssault`、`SetBoardingMissionPlan`（`SabotageSpecial` / `DestroyShip` 自动按船体风格映射到器官采样/圣柜窃取/神经节毒杀）、`DispatchBoardingWave`、`TriggerBoardingEmergency` 与 `InfiltrateShipIntel`。
- **拒绝向 `GroundUnitKind` 无节制塞入永久兵种膨胀 UI**：噬星虫潮免疫单位仅新增 **2 种纯非人生物免疫兵种**（`SwarmPhagocyteSwarm` 溶蚀白胞虫群、`SwarmAntibodyStalker` 骨刃抗体猎手），严格 `is_non_human = true`，不可招募、不可登陆行星，仅在活体虫舰内生成。
- **拒绝让小型 `Corvette` 野生/虫舰强塞 36 格**：轻艇统一 1 层 6 格紧凑布局；巡洋舰 2 层 18 格；新增 4 大野生阵营远征旗舰 & 噬星母巢巨兽为 3 层 36 格（带 2 格深核）。
- **拒绝在虫潮第一幕让小股自杀队秒破 100% 弱点尸检**：单次 `BioExcision` 严格封顶（巡洋级 `+800 bp`、巨兽级 `+1_500 bp`，同政权/同联盟 90 日边际递减），确保三幕弧线仍需实战残骸 + 钻体采样协同推进。

---

## 2. 整体架构与精确模块契约

### 2.1 系统数据流图
```text
wild_factions.rs / void_swarm.rs (创舰/远征旗舰孵化)
        │  build_alien_deck_layout(style, chassis, ship_id_seed)
        ▼
ship/alien_hulls.rs (新增纯整数模块) ──► ShipDeckRuntimeState (含 HullArchitectureStyle + AlienCompartmentKind)
        │
        ▼
ship/boarding_graph.rs (u64 特质掩码 + 统一 effective_defense())
   ├── spawner_mask (铁牙菌槽 / 硅枢铸炉 / 裂隙祭坛 / 虫潮免疫腺)
   ├── hazard_vacuum_mask / hazard_acid_mask / hazard_fear_mask
   ├── phase_node_mask (织星光棱 2 跳) / rift_fold_mask (裂隙 3 日动态边)
   ├── self_healing_entry (虫潮破口 2 日无守自动愈合)
   └── Alien InternalDefenseKind (8 种异质防御设施，与有效战斗/UI 共用)
        │
        ▼
boarding_combat.rs + ship_intel.rs + combat_intel.rs
   ├── 铁牙随机化骨架 -> ClassIntel 仅公开基础尺度，不共享单舰窝棚布局
   ├── 虫潮活体免疫应答 & 破口自愈 -> 100% force_transfer 零漂移
   ├── 终局差异化结算 (拆解废料 / 星图密钥 / 圣柜 FoM / 圣火净化 / 尸检采样 / 深核秒杀)
   └── 0 外部印钞 (SFC 严格守恒) & 织星 18,000 魂火精确核销
        │
        ▼
projection.rs (SeatView) ──► sc-cli/render.rs + web/js/ship_deck_svg.js + ship_cutaway_tabs_ui.js
                               └── 5 套专属船体轮廓/配色 + web/assets/ship_designer/alien/*.webp (20 张)
```

### 2.2 精确数据结构扩展（全 `#[serde(default)]` 旧存档 100% 兼容）

1. **`crates/sc-core/src/v2/ship/layout.rs`**：
   - 新增 `HullArchitectureStyle`（`#[serde(default)]` 在 `DeckLayout` 上）：
     ```rust
     #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
     #[serde(rename_all = "snake_case")]
     pub enum HullArchitectureStyle {
         #[default]
         ImperialModular,          // 人类诸帝国规整模块化
         IronfangShantyHulk,       // 铁牙废土拼焊窝棚巨舰
         StarweaveCrystalArk,      // 织星晶骨曲廊古舟
         SilicantVacuumForge,      // 硅枢无氧熔炉圣殿舰
         InversewakeRiftCathedral, // 裂隙亚空间畸变回廊舰
         VoidSwarmBioLeviathan,    // 噬星虫潮活体生物巨兽
     }
     ```
   - 新增 `AlienCompartmentKind` 并作为 `FixedCompartment::AlienCompartment { kind: AlienCompartmentKind }` 单一新变体加入 `FixedCompartment`（保持旧人类变体 0 破坏！）：
     - **铁牙（4）**：`ShantyWarrens`（乱搭铁皮窝棚）、`ScrapBoilerPit`（土法超压锅炉）、`FungalBilgeVat`（底舱孢子菌槽）、`WarbossScrapThrone`（酋长废铁王座）
     - **织星（4）**：`PrismWeaveLoom`（光棱织网中枢）、`SoulChoirSanctum`（魂火共鸣圣殿）、`StarlightSailHeart`（星帆聚能核心）、`ResonanceSpire`（共鸣尖塔）
     - **硅枢（4）**：`VacuumServoFoundry`（无氧义体铸炉）、`MoltenCoolantConduit`（熔融钠冷管廊）、`RelicDataVault`（古纪元蓝图圣柜）、`ForgeCogNexus`（圣铸逻辑主枢）
     - **裂隙（4）**：`RiftFissureCorridor`（裂隙畸变回廊）、`ShiftingFoldPortal`（折叠错位门）、`EntropyAltarCore`（熵蚀祭坛核心）、`WhisperingHelm`（低语骨骸舰桥）
     - **噬星虫潮（5）**：`ChitinCarapaceChamber`（穿孔甲壳体壁）、`DigestiveAcidStomach`（强酸消化胃囊）、`ImmunePhagocyteGland`（活体免疫吞噬腺）、`BioPlasmaOrgan`（生物等离子胃炮/孵化腹腔）、`SynapticBrainGanglion`（深核生物电主神经节） + `VascularArtery`（活体大动脉竖井，跨层高速血管）
   - 在 `DeckLayout` 上新增 `#[serde(default)] pub architecture_style: HullArchitectureStyle` 与 `#[serde(default)] pub unique_hull_topology_seed: u64`（用于铁牙每舰随机窝棚与裂隙动态折叠哈希）。

2. **`crates/sc-core/src/v2/ship/boarding_graph.rs`**：
   - 扩展 `InternalDefenseKind`：保留人类 4 种，新增 8 种异质防御设施：
     `ScrapJunkBarricade`（焊死废铁障）、`JuryRiggedFlakNest`（不吃电铆钉土炮巢）、`HardlightPrismWall`（硬光折光壁）、`HarmonicDisruptorNode`（谐波晶塔）、`RailServoSentry`（导轨机仆哨）、`WailingBoneWard`（哀嚎骨刺结界）、`MuscularSphincterValve`（肌肉括约肌瓣膜）、`AcidSporePolyp`（供血喷酸息肉囊）。
   - 在 `BoardingGraph` 新增 `architecture_style: HullArchitectureStyle` 及 6 个轻量 `u64` 掩码：`spawner_mask`、`acid_hazard_mask`、`permanent_vacuum_mask`、`fear_aura_mask`、`phase_node_mask`、`rift_fold_mask`（仅 48 字节，零动态分配）。

3. **`crates/sc-core/src/v2/wild_factions.rs` & `void_swarm.rs`**：
   - `faction_combat_capabilities(VOID_SWARM_POLITY_ID)` 调整为 `can_board: false, can_be_boarded: true, can_capture_hull: false`；同时在 `boarding_combat::launch_boarding_assault_with_plan` 中加门禁：**对 `VOID_SWARM_POLITY_ID` 仅允许 `HullClass::Cruiser | HullClass::Battleship`（禁止对小型 `Corvette` 撕裂战虫跳帮）且强制拦截 `CaptureHull`（自动拒绝或要求 `SabotageSpecial` / `DestroyShip` / `DelayPinning`）**！
   - `wild_factions.rs` 为 4 大野生阵营各新增 1 种 **Capital（3 层 36 格）远征旗舰**，仅在 `ActiveInvasion` 启动且当前无存活旗舰时用 `ecological_stock`（织星严格扣除对应魂火 `committed`）合法孵化 1 艘（绝不凭空免费印船）。
   - `void_swarm.rs` 为 `Cruiser`（`Medium` 2 层 18 格）和 `Battleship`（`Capital` 3 层 36 格）在孵化时自动挂载 `ShipDeckRuntimeState`（`HullArchitectureStyle::VoidSwarmBioLeviathan`）。

4. **`crates/sc-core/src/v2/ship/alien_hulls.rs`（新增独立模块）**：
   - 封装 5 套纯整数确定性多甲板生成器 `build_alien_deck_layout(style, chassis, seed)` 与 `init_alien_ship_deck_runtime(ship, style, seed)`，零浮点、零 `HashMap`。
   - 保证任何生成布局在 `BoardingGraph` 下 **100% 弱连通**（特别是铁牙随机窝棚与裂隙动态折叠后执行 64 位位运算 BFS 连通性校验）。

---

## 3. 五大势力差异化核心算法与正确性不变量

### 3.1 铁牙孢子战帮 (`IronfangShantyHulk`)
- **确定性不对称窝棚拓扑**：以 `DetRng(ship_id_hash)` 将非核心格按权重随机分配为 `ShantyWarrens`（45%）、`ScrapBoilerPit`（20%）、`FungalBilgeVat`（15%）、`JunkDeadEnd`（10% 高防路障）与 1 个 `WarbossScrapThrone`（舰桥）。
- **情报不可套用**：`ship_intel::record_combat_cell_discovery` 对 `IronfangShantyHulk` **不写入 `class_intel`**（仅写入单舰 `ship_intel_delta`），因为“每艘铁牙拼铁船都是老大瞎焊出来的”。
- **独立防御与生态规则**：
  - `JuryRiggedFlakNest`（在 `ShantyWarrens`/`WarbossScrapThrone`）在 `effective_defense()` 中**忽略 `!is_powered`**（断电照样 `Active`！）；但当攻方包含 `SubterraneanSapper` 时，该格 `door_hp_bp` 与 `flak` 磨损翻倍（`2×`）且防御加成减半。
  - `FungalBilgeVat`：每 2 天（`camp.days_elapsed % 2 == 0`）若未被攻方控制，在该格生成 `min(400, 1200 - def_in_vat)` 名 `IronfangMob`（`is_non_human = true`，总战役菌槽增援上限 `3_600` 人防无限拖局）。
  - `ScrapBoilerPit`：首次被攻方打进或破袭时，触发 1 次一次性「土锅炉炸膛」：格内攻守各损 `18%`（`0` 漂移走 `force_transfer`），同时令目标舰 `effective_thrust_bp = effective_thrust_bp.min(3_000)`。
  - **王座斩首崩盘**：`WarbossScrapThrone` 被攻方无争议占领仅需 **1 天**（而非 3 天）即触发铁牙残军内讧投降；终局不把破烂铁船编入人类正规舰队，而是**直接拆毁（`finalize_ship_removal`）并向攻方母星补给仓注入合法实物战利品**（`alloy + composites` 按船体等级定量发放，并给母国巨企增加 `+1` 推进试车实证样本，0 `External` 印钞！）。

### 3.2 织星古舟遗裔 (`StarweaveCrystalArk`)
- **光棱 2 跳折光机动**：在 `advance_single_boarding_campaign_day` 守方移动阶段，若 `energy_pool_mask`（`StarlightSailHeart`）未被攻占且 `power_gear != Offline0`，位于 `phase_node_mask`（`PrismWeaveLoom`）的织星守军可沿 `phase_node_mask` 的 2 跳最短路瞬移增援任一交火光棱格（严格限制在 `phase_node_mask` 内，绝不违背非光棱格 1 跳约束）。
- **魂火圣殿与严格 `18,000` 守恒**：
  - `SoulChoirSanctum`（深核或主甲板中心）未失守时，邻格守军获 `+2_000 bp` 防御与 `-25%` 阵亡率；
  - 织星舰内守军每战死 `D` 人，通过 `wild_factions::record_starweave_boarding_soul_loss(world, D)` 将已投入魂火精准转入 `starweave_souls_lost`（与战船销毁时的魂火结算**互斥去重**，见风险 #3 守恒证明！）；
  - 当织星守军阵亡达到初始守军 `40%` 且圣殿受威胁时，主动触发「魂火回迁」，剩余守军有序脱离并启动自毁晶化锁死。
- **终局规则**：`can_capture_hull = false`（或夺桥后自动触发晶化锁死转为 `RelicSpoils`）：攻方完成 `SabotageSpecial` 或压制 `ResonanceSpire` 后，自动点亮 3 颗未探明外环星系（探索星图密钥）并为母国巨企提供 `+180` 超导/火控实证样本。

### 3.3 硅枢铸炉修会 (`SilicantVacuumForge`)
- **全舰天生硬真空 + 高温**：`permanent_vacuum_mask == valid_cells_mask`！战役创建时直接把全船标为无氧高压区（无需触发抽真空），`resolve_front_round` 自动启用 `vacuum_toxic = true` 与高温消耗，使 `ExoHazmatRanger`（0 真空/热损 + `+35%` 极端环境战力）和 `GenePaladin` 成为攻入硅枢舰的核心主力。
- **自动义体铸炉**：只要 `ForgeCogNexus`/`EnergyPool` 不断电，未失守的 `VacuumServoFoundry` 每 3 日自动修复本船 1 处受损 `RailServoSentry`（`+2_500 bp`）并组装 `250` 名 `SilicantCyberGuard`（`is_non_human = true`，总上限 `2_500`）。
- **应急动作映射**：`TriggerBoardingEmergency::VentFrontline` 在硅枢舰上自动表现为「**超热钠冷泄放**」（对非绝热单位额外造成 `8%` 灼伤，`ExoHazmatRanger`/`GenePaladin` 免疫）。
- **终局与圣柜窃取**：`SabotageSpecial` 目标 `CitadelBridge` / `OrdnanceMagazine` 映射为撬开 `RelicDataVault`（1 日破译 + 撤离），成功撤回母舰后为本国巨企注入 `+350` 材料/工艺 `FoM` 研发样本（0 印钞）；整舰攻占后亦可选择逆向拆解。

### 3.4 裂隙熵蚀战团 (`InversewakeRiftCathedral`)
- **非欧几何动态折叠边（保证图连通！）**：每 3 日（`days_elapsed % 3 == 0`），按 `DetRng(hull_seed ^ days_elapsed)` 在 `rift_fold_mask` 格之间激活 **1 条额外跨层/跨区临时折叠边**（叠加在基础连通图之上——**只增临时捷径、绝不删除基础主干边**，从而 100% 数学保证图永不分裂、永不产生孤岛死循环！），并在 `SeatView` 输出 `active_rift_fold_edges: Vec<(u8, u8)>` 供 SVG 渲染紫色扭曲虚线。
- **恐惧灵气与迷雾回潮**：`fear_aura_mask` 格内非免疫人类兵种受 `-2_000 bp` 攻防压制，且 `days_elapsed % 3 == 0` 时未驻留攻方部队的已探明格重新退回迷雾（`GenePaladin` 所在格及其 1 跳邻格完全免疫恐惧与迷雾回潮！）。
- **熵蚀祭坛反哺**：`EntropyAltarCore` 完好时，每累计阵亡 `500` 人在祭坛格召唤 `200` 名 `InverseHushZealot`（`is_non_human = true`，总上限 `2_400`）。
- **终局规则**：`can_capture_hull = false`（禁止将高度腐化战舰编入正规舰队）→ 攻占后自动「圣火净化焚毁」，永久扣除裂隙战团 `450` 点 `ecological_stock` 并奖励攻方 `+600 bp` 战分与 `+1` 深空奇物样本。

### 3.5 深空噬星虫潮 (`VoidSwarmBioLeviathan`) — 活体巨兽内脏解剖战
- **准入门禁（遵循用户选项 2A）**：
  - 仅 `HullClass::Cruiser`（`酸蚀喷吐巨虫`，2 层 18 格：表皮甲壳层 `z=1` / 体腔脏器层 `z=0`）和 `HullClass::Battleship`（`噬星母巢巨兽`，3 层 36 格：表皮甲壳层 `z=1` / 体腔脏器层 `z=0` / 深核神经脉管层 `z=-1`）可被跳帮；小型 `Corvette` 禁止跳帮。
  - `CaptureHull` 对 `VoidSwarmBioLeviathan` 严格禁用（命令层校验返回明确中文提示：“噬星母巢巨兽系活体星海生物，无法夺舰操控，请选择「活体器官采样」或「深核神经斩首」！”）。
- **活体免疫系统逐级应答（取代传统兵营！）**：
  - 战役第 0 日初始体内只有少量表皮寄生巡检细胞（`SwarmPhagocyteSwarm`: 巡洋 `800` / 巨兽 `1_800`）；
  - 当任意 `ImmunePhagocyteGland` 未被摧毁/控制时，按战役天数升级免疫应答级别 `immune_level = min(3, 1 + days_elapsed / 3)`：
    - `Lv.1`（D1–D2）：每 2 日在腺体格分泌 `350` 名 `SwarmPhagocyteSwarm`（高数量轻甲溶蚀细胞）；
    - `Lv.2`（D3–D5）：每 2 日沿 `VascularArtery`（动脉竖井，`13_500 bp` 高速）派出 `220` 名 `SwarmAntibodyStalker`（高破甲近战免疫猎手）；
    - `Lv.3`（D6+）：免疫风暴，每次 `350` 猎手 + `400` 白胞（总战役免疫产出上限：巡洋 `4_500` / 巨兽 `9_000`，杜绝死锁）。
- **活体表皮 2 日自愈封口（最高张力机制！）**：
  - 记录每个 `entry_breach_cell` 的 `unmanned_days: BTreeMap<u8, u8>`：若某破口格既无攻方驻守也未持续强攻，连续 `2` 日后甲壳自愈闭合（从 `entry_breach_cells` 移除并记录日志“【甲壳自愈封口】”）；
  - 只要攻方还留有哪怕 1 个未闭合破口，或攻方主动消耗 1 日由 `VoidBreacher`/`SubterraneanSapper` 从内向外“紧急切壳逃生”（付 `15%` 强行破壁损耗），即可合法撤回母舰；若全破口闭合且无法切壳直到超时/舰毁，按 `force_transfer` 原子结算全灭（`0` 人口漂移！）。
- **胃酸腔室与应急蠕动挤压**：
  - `DigestiveAcidStomach` 自带 `acid_hazard_mask`（类似高温强酸腐蚀，常规步兵每日额外 `6%` 腐蚀伤，`ExoHazmatRanger` `0%`，`GenePaladin` `1%`）；
  - 巨兽 AI/守方紧急动作触发「体腔蠕动挤压」（12 日冷却，对交火体腔非重甲攻方造成 `8%` 挤压伤并将进度回推 `-2_000 bp`）。
- **两大核心任务与三幕弧线防崩坏平衡**：
  1. **`BioExcision`（复用 `SabotageSpecial` targeting `BioPlasmaOrgan` / `ImmunePhagocyteGland`）**：
     - 攻方进入目标脏器格并无争议采样 1 日 → 切下活体组织样本并自动切入 `Extracting` 阶段；
     - **样本必须由至少 1 名活体突击队员安全撤回友方母舰才生效！**（中途团灭则样本丢失，绝不白嫖！）；
     - 生效后调用 `combat_intel::record_bio_excision_autopsy_sample(world, polity_id, hull_class)`：巡洋级直接增加 `+900 bp`（9%）、巨兽级增加 `+1_600 bp`（16%）的 `VoidSwarm` 弱点尸检进度（同势力 60 日内递减至 `50%`，防止无限刷满 100% 跳过三幕剧！），同时给全人类 `TradePact` 盟友同步分享 `60%` 尸检进度！
  2. **`NeuralKill`（复用 `DestroyShip`）**：
     - 突入封闭深核 `SynapticBrainGanglion`（巨兽在 `z=-1` 深核，必须先切开动脉或钻穿体壁！）连续布设热能神经毒药/焚化炸药 `2` 日 → 触发 `1` 日撤离倒计时 → 倒计时归零触发 **内部神经网络熔毁**，通过 `finalize_ship_removal` 直接一击彻底击杀巨兽（常规火炮极难秒杀的 `BioLeviathan` 可靠特种斩首击杀！）。

---

## 4. 关键风险、边界陷阱与逃生舱（6 大必防硬坑）

1. **陷阱 1：铁牙随机不对称布局污染 `ClassIntel` 导致跨舰情报错位**
   - *故障链*：若 2 艘 `wild_ironfang_holds_cruiser` 共用同一 `blueprint_id` 但 `unique_hull_topology_seed` 不同，把船 A 的 `WarbossScrapThrone` 坐标写进 `class_intel` 会导致攻打船 B 时标注错乱甚至引发 `vtruth` 单测失败。
   - *缓解*：`ship_intel.rs` 按 `HullArchitectureStyle::uses_shared_class_intel()` 分流——`IronfangShantyHulk` 返回 `false`（仅写单舰 `ship_intel_delta`），且 `ViewShipBoarding` 标注“废土拼焊非标舰·每舰布局独立”。
2. **陷阱 2：虫潮破口 2 日自愈把撤离中的人类陆战队卡死在 `Extracting` 引发永久死锁或 `OriginCohort` 漂移**
   - *故障链*：攻方切完样本进入 `Extracting`，却发现唯一破口在前一天自愈封死，`exit_mask == 0` 导致部队永不撤离也不战斗，拖到 `HardCapTimeout` 或舰毁时未正确核销 `attacker_by_cell`。
   - *缓解*：① `Extracting` 阶段若 `exit_mask == 0`，允许攻方自动朝最近暴露外体壁格移动并耗时 1 日执行「内壁强切逃生（`15%` 损耗）」重开临时出口；② 无论超时或沉舰，统一走 `conclude_boarding_repatriate_only` / `destroy_boarded_ship_cleanly` 经 `force_transfer` 原子结算，`0 persons` 漂移。
3. **陷阱 3：织星古舟魂火在「跳帮战死」与「整舰沉毁」两处双扣破坏 `18,000` 守恒**
   - *故障链*：织星巡洋舰建船时已从 `free` 扣除 `1_000` 魂火进 `committed`；若跳帮内战再单独把 `300` 名守军计入 `lost`，之后该舰又被炮火击沉把整舰 `1_000` 计入 `lost`，就会多扣 `300` 导致 `free + committed + lost != 18_000`！
   - *缓解*：在 `WildFactionState` 或船上严格保持单源：`committed` 始终由**在场织星舰船配额 + 据点守军**合计，舰内跳帮伤亡只在 `reconcile_starweave_souls` 里按单舰剩余魂火配额 `ship_soul_budget` 扣减（单舰累计魂火损失上限严格锁定为该舰初始投入配额，舰毁时只转结“尚未扣减的剩余配额”至 `lost`！）。
4. **陷阱 4：裂隙动态折叠门把连通图改断导致 BFS 返回 `None` 或部队永久困死**
   - *故障链*：若折叠门把原边删除再连新边，可能把主舰桥或入口割裂成不连通分量。
   - *缓解*：**叠加式折叠边协议（Additive-Only Fold Edge）**——基础 3D 骨架边永不删除，每 3 日仅在 `rift_fold_mask` 间**额外激活 1 条非欧捷径边**，100% 数学保证强连通且每 3 日变化肉眼可见、充满新鲜感。
5. **陷阱 5：虫潮活体采样过强导致第 46 年就刷满 100% 弱点破译，破坏三幕史诗危机弧线**
   - *故障链*：7 个 AI 帝国同时对 20 艘虫舰发起 `BioExcision`，1 个月就刷到 `100%` 弱点破译，第一幕压迫感瞬间蒸发。
   - *缓解*：① AI 仅在拥有 `ExoHazmatRanger` 或 `GenePaladin` 且护航舰队足够时才发起钻体采样（并非无脑送死）；② 单次采样须活着撤回才计分；③ 引入全局/同盟 60 日衰减池（单次基础 `+800 / +1_500 bp`，同 60 日窗口内后续采样减半，单月全局上限 `+2_500 bp`）。
6. **陷阱 6：为所有野生舰与虫舰构建 `ShipDeckRuntimeState` 拖慢 100 年压测（当前 `417.51s`，距 `420s` 仅余 `2.5s`！）**
   - *故障链*：若在 `military.rs` 炮战中对每艘野生/虫舰每轮都跑完整 7 步 3D 穿透循环，或在静默日扫描所有异质舰，会立刻突破 `420s`！
   - *缓解*：**惰性实例化 + 零静默日开销**——① 野生/虫舰仅在**中型/大型舰进入 `active_boardings`、被玩家选中检视剖面、或被间谍渗透**时才惰性生成并缓存其 `ShipDeckRuntimeState`（按 `ship_id` 确定性生成，所以提前生成与惰性生成**逐比特完全等价**！）；② 常规空间炮战继续走高速纯整数汇总伤害，只在发生跳帮或玩家打开剖面台时激活 3D 舱室态——**100 年压测非跳帮日增量耗时严格接近 `0.00 ms`！**

---

## 5. 待核验与重点权衡的开放问题（供合并与 Stage 5 红队深挖）

1. **惰性生成 `ShipDeckRuntimeState` 与炮战外表面破口 (`face_hp_bp`) 的一致性**：若野生/虫舰平时不挂载 `ShipDeckRuntimeState`，炮战将其打至 `hp <= 75%` 时如何确保外部破口位置与惰性生成后的 3D 甲板状态一致？是否应在 `init_alien_ship_deck_runtime` 时按当前 `hp_ratio` 确定性预同步外层破损？
2. **虫潮巨兽跳帮与 `military.rs` 炮火压制的协作**：当人类敢死队钻进一只 `噬星母巢巨兽` 体内切器官时，友方舰队炮火应如何避免在 1 天内把巨兽连人带虫一起炸死（复用现有 `boarding_suppression_modifiers` 还是为 `VoidSwarmBioLeviathan` 设专属 `SuppressAndExtract` 协同）？
3. **铁牙/织星/硅枢/裂隙 4 艘新增 3 层 36 格远征旗舰的战力定标**：既要打起来有史诗压迫感、逼迫玩家想用跳帮破局，又不能在 Y010–Y040 打破现有 Y045 全 7 人类文明存活红线与 `CrisisDirector` 预算平衡。
4. **前端 20 张离线 `.webp` 美术资源体积与加载性能**：如何控制每张 `.webp` 体积（`<= 40KB`）、保持正交俯视构图统一性，并与红蓝常规兵力点阵、七大精锐图标、防御图标和战争迷雾在高对比度下不打架？

---

## 6. MVP 优先的分阶段落地路线与可量化验收指标

### 离线原创 `.webp` 美术资产规划（`web/assets/ship_designer/alien/`，共 20 张）
- **5 张专属船壳正交甲板底图**（`bg_ironfang_hulk.webp`、`bg_starweave_ark.webp`、`bg_silicant_forge.webp`、`bg_inversewake_rift.webp`、`bg_voidswarm_bio.webp`）
- **15 张专属舱室/活体器官正交俯视贴图**（每势力 3 张核心代表舱室，清晰区别于人类钢构）：
  - 铁牙（3）：`tile_ironfang_shanty.webp`（废土铁皮窝棚）、`tile_ironfang_boiler.webp`（土法超压锅炉）、`tile_ironfang_fungal_throne.webp`（底舱菌槽/废铁王座）
  - 织星（3）：`tile_starweave_prism.webp`（光棱织网曲廊）、`tile_starweave_sanctum.webp`（魂火共鸣圣殿）、`tile_starweave_sail_spire.webp`（星帆晶核/共鸣尖塔）
  - 硅枢（3）：`tile_silicant_foundry.webp`（无氧义体铸炉）、`tile_silicant_coolant.webp`（熔融钠冷管廊）、`tile_silicant_vault.webp`（古纪元蓝图圣柜）
  - 裂隙（3）：`tile_inversewake_corridor.webp`（紫黑畸变回廊）、`tile_inversewake_fold.webp`（非欧折叠错位门）、`tile_inversewake_altar.webp`（熵蚀祭坛核心）
  - 噬星虫潮（3）：`tile_swarm_stomach.webp`（强酸消化胃囊）、`tile_swarm_immune.webp`（免疫吞噬腺与搏动动脉）、`tile_swarm_ganglion.webp`（深核生物电神经节与甲壳壁）

### 分阶段实施与量化验收门禁
- **Phase A（Rust 核心结构与 5 套异质拓扑生成器）**：`ship/layout.rs`、`ship/alien_hulls.rs`、`ship/boarding_graph.rs`（含 8 种异质防御与 `effective_defense()` 统一评估），全字段 `#[serde(default)]`。
  - *门禁*：旧存档反序列化 100% 通过；5 种风格 × 3 尺度 100% 图连通单测；0 `HashMap`、0 浮点。
- **Phase B（异质跳帮机制 + 虫潮活体免疫/采样/斩首 + 野生旗舰）**：`boarding_combat.rs`、`ship_intel.rs`、`wild_factions.rs`、`void_swarm.rs`、`combat_intel.rs`、`ground_warfare.rs`（2 种虫潮免疫单位）。
  - *门禁*：新增 ≥ 8 项专项单测（铁牙随机布局不污染 `ClassIntel` + 不断电炮巢 + 菌槽刷兵 + 斩首崩盘；织星 2 跳折光 + 18,000 魂火零双扣；硅枢永久真空 + 铸炉自修 + 圣柜科研样本；裂隙 3 日折叠保连通 + 基因禁卫净化；虫潮巨兽禁 `CaptureHull` + 免疫升级 + 2 日破口自愈 + 活体采样加速 `WeaknessAutopsy` + 深核神经斩首 `0` 人口/资金漂移）。
- **Phase C（离线 20 张 `.webp` 美术 + `SeatView` / `sc-cli` / 沉浸式异质 SVG UI）**：并行 `image-generator` 生成并压缩 20 张 `.webp`；更新 `projection.rs`、`render.rs`、`ship_deck_svg.js`、`ship_cutaway_tabs_ui.js`（虫潮解剖层电梯标签、5 种异质船壳轮廓与配色、裂隙紫色折叠连线、虫潮免疫等级与破口愈合倒计时徽章）。
  - *门禁*：全 24 个 JS `node --check` 通过；`sc-cli state` 完整呈现异质船体风格、免疫等级、破口倒计时与采样收益；`ego-browser` 实机核验 5 种异质剖面视觉渲染与无刷新实时同步。
- **Phase D（全工作区单测 + 百年基准压测门禁）**：
  - *门禁*：`cargo test --release --workspace` 100% 通过且 0 警告；1 线程 vs 多核确定性逐比特一致；100 年压测 `0 mCr` / `0 persons` 漂移、总耗时 **`<= 420s`**、`P95 <= 12.0ms`（借惰性初始化不增开销并顺手再挤出一点性能余量）、虫潮三幕正常推进至 `Purged` 且发生真实活体巨兽跳帮采样/斩首事件。
