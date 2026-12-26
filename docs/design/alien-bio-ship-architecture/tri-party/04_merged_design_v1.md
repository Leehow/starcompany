# Merged Architecture Specification v1 (`04_merged_design_v1.md`): Asymmetric Non-Human & Living Bio-Ship Interior Architectures

> **Stage 4 · Coordinator Synthesis**
> **Inputs**: `00_context_pack.md`, `01_draft_party_a.md` (Host Agent), `01_draft_codex.md` (Codex `gpt-6.3-astra`, `effort=medium`), `lit=off`.
> **Status**: Ready for Stage 5 Blind Adversarial Red-Team Review (`effort=high`).

---

## 1. Cross-Model Comparison & Decision Matrix

| Architectural Axis | Party A (`Host`) | Party B (`Codex gpt-6.3-astra`) | Adopted Synthesis & Rationale |
|---|---|---|---|
| **Core Data Model on `DeckLayout`** | Add `FixedCompartment::AlienCompartment` variant directly | Keep `FixedCompartment` as engineering compatibility layer + add `DeckLayout.alien: Option<AlienLayout>` (`style`, `generator_rev`, `cells`, `blocked_edges`, `phase_edges`) | **Adopt Party B (`DeckLayout.alien: Option<AlienLayout>`)**: Zero churn to existing human `ship/physics.rs`, `networks.rs`, `damage.rs`, `diagnose.rs` match arms; `None` preserves 100% human behavior; `AlienCellKind` cleanly takes over visuals, defenses, hazards, and boarding semantics. |
| **Runtime Instantiation Timing** | Lazy-instantiate `ShipDeckRuntimeState` on first boarding/inspection/espionage | Synchronously compile & register `ShipDeckRuntimeState` on wild/swarm ship spawn; migrate old saves on first write; **forbid read-only `SeatView` mutation** | **Adopt Party B**: Never mutate world in `SeatView`! Spawning ~40–120 wild/swarm ships across 100 years costs `< 5ms` TOTAL once; space combat keeps fast `FrozenShipSpecs` untouched so daily tick overhead on non-boarded ships is strictly `0`. |
| **Graph Topology & Connectivity** | Weighted random assignment + post-check BFS; additive single random fold edge every 3d | Spanning-tree `T` backbone + style edges (`Ironfang`: `T + 35%` extra + `blocked_edges`; `Inversewake`: `E(t) = T ∪ {e \| open_phase == ((t+offset)/3)%3}`) | **Adopt Party B's Spanning-Tree `T` + 3-Phase Predictable Edges**: Provably connected on every seed (`0` island bugs), predictable tactical rhythm for players on Rift hulls, and genuine chaotic dead-ends on Ironfang shanty hulks. |
| **Ironfang Shanty Mechanics** | Non-shared per-hull intel (`class_intel` disabled), power-independent `JuryRiggedFlakNest`, `FungalBilgeVat` capped reinforcements, explosive `ScrapBoilerPit`, 1-day `WarbossScrapThrone` decapitation rout | `blocked_edges` junk barricades (`4500` -> `8500` for Breachers), single-detonation `ScrapBoilerPit` (`hp <= 3000`, `1800bp` cell / `600bp` neighbor), salvage strictly from registered stock | **Merge Best of Both**: Keep `blocked_edges` junk walls (cleared by `VoidBreacher`/`SubterraneanSapper`), power-independent `JuryRiggedFlakNest`, single-detonation `ScrapBoilerPit`, finite `AlienRuntime.reinforcement_reserve` for `FungalBilgeVat` (0 infinite spawn!), 1-day `WarbossScrapThrone` collapse, per-hull-only intel (zero `class_intel` cross-leak), and strict non-minting material/intel spoils. |
| **Starweave Crystal Mechanics** | 2-hop `PrismWeaveLoom` phase mobility + `SoulChoirSanctum` shield + soul-recall extraction + star-chart spoils | `k` = intact prisms within 2 crystal hops -> `def = 10000 + 1800*min(k,3)`, `adv = 10000 - 900*min(k,3)`; `SubterraneanSapper` `2x` prism demo; per-ship committed soul balance `s` (zero double-deduct!) | **Adopt Party B's Resonance Formula + Soul Balance Accounting, paired with Party A's `SoulChoirSanctum` Recall & Star-Chart Intel Spoils**: Eliminates 2-hop movement edge-case bugs while making "cut crystal prisms first" deeply tactical, and guarantees exact `free + committed + lost == 18_000` with zero double-deduction! |
| **Silicant Forge Mechanics** | Permanent vacuum hull + `VacuumServoFoundry` self-repair + `Thermal Flush` emergency + `RelicDataVault` FoM samples | Power ratio `p ∈ [0,10000]` -> `def = 10000 + 4500*p/B`, `hazard = 200 + 700*p/B` (`ExoHazmatRanger` `1/4x`), cutting power removes thermal burn leaving base `200bp` vacuum | **Adopt Party B's Power-Coupled Vacuum+Thermal Formula + Party A's `VacuumServoFoundry` Finite Repair & `RelicDataVault` Heist**: Cleanest integer physics, makes `ExoHazmatRanger` & cutting `EnergyPool` synergistic without magic special-cases. |
| **Inversewake Rift Mechanics** | Additive fold edges, `fear_aura` + fog-regrowth countered by `GenePaladin`, `EntropyAltarCore` ghost spawn, `can_capture_hull = false` | 3-phase `E(t) = T ∪ phase_edges(t)` (`15000bp` shortcut vs `7000bp` corridor), in-flight moves lock permission on departure, `GenePaladin` cuts entropy hazard `800bp -> 300bp`, `can_capture_hull = false` | **Adopt Party B's 3-Phase Predictable Edges + Departure Lock + `800 -> 300bp` Paladin Counter + Party A's `EntropyAltarCore` Finite Reserve & Sanctified Purge Spoils**. |
| **Void Swarm Living Bio-Leviathan** | `Cruiser` (2-deck 18c) & `Battleship` (3-deck 36c) only; 2 new living immune unit kinds (`SwarmPhagocyteSwarm`, `SwarmAntibodyStalker`); 2-day binary breach closure; `SabotageSpecial` Bio-Excision (`+900/+1600bp`) + `DestroyShip` NeuralKill | `Cruiser` & `Battleship` only; `immune_bp = min(10000, 300t + 800d)`, `acid_bp = 600 + 1400*immune/B`, `heal_bp = 400 + 600*immune/B`; finite ship `immune_reserve`; progressive breach openness `10000 -> 0` (re-openable via emergency breach); Medium requires destroying >=1 protecting immune node before NeuralKill; `SabotageTarget::VisceralSample` bound to real surviving slice, once per ship, per-polity crisis cap & Act-aware cap | **Merge Party B's Mathematical Rigor with Party A's 2 Living Immune Unit Species & Act-Progression Tuning**: Adopt progressive breach openness `10000 -> 0`, finite `immune_reserve`, Medium protecting-node gate, `SabotageTarget::VisceralSample` bound to surviving extracted squad (`once per ship`), AND Party A's 2 distinct immune organisms (`SwarmPhagocyteSwarm` + `SwarmAntibodyStalker`) plus calibrated Act-friendly sample caps (`Medium +500bp`, `Capital +950bp`, polity crisis cap `2_800bp`, Act1 cap `4_500bp` so daring Act-1 raids CAN push over the `4_000bp` Act-2 breakthrough without trivially skipping Act 2/3!). |
| **Offline `.webp` Art Pack** | 20 tiles (5 backdrops + 15 tiles) | 32 tiles (4 wild × 6 + Swarm × 8), `512×512` tiles / `1024×1024` hull backdrops, subdued center contrast for troop dots & elite icons, **zero URL leak on fog-unknown cells** | **Adopt 25–30 Crisp `.webp` Assets (`5` hull backdrops + `20` distinct alien/organ tiles, `<= 45KB` each, low-contrast centers, strict zero-URL fog leak)**: Strikes optimal visual richness vs generation & repo footprint. |
| **100-Year Performance Budget** | Lazy runtime creation; zero idle-day scans | Baseline has only `2.49s` headroom (`417.51s <= 420s`) and `P95 = 12.49ms > 12.0ms`; MUST profile & trim real daily hotspot in Phase 0/2 to hit `<= 420s` AND `P95 <= 12.0ms`! | **Adopt Party B's Hard Performance Mandate**: Add micro-phase timing to `two_century_7civ_swarm_bench` AND trim a genuine existing daily hotspot so final 100y bench passes BOTH `<= 420s` AND `P95 <= 12.0ms`! |

---

## 2. Unified Architecture & Exact Module Contracts

### 2.1 High-Level Data Flow
```text
wild_factions.rs (4 Factions: Corvette / Cruiser / 1 ActiveInvasion Battleship Flagship)
void_swarm.rs    (Void Bio-Swarm: Cruiser 18c / Battleship 36c Bio-Leviathan)
          │
          ▼ compile_alien_layout(style, chassis, seed)  [crates/sc-core/src/v2/ship/alien_hulls.rs]
DeckLayout {
  chassis, blocks (FixedCompartment compat role), surface_mounts, external_mounts,
  alien: Some(AlienLayout { style, generator_rev, cells, blocked_edges, phase_edges })
}
  + ShipDeckRuntimeState { ..., alien_runtime: Option<AlienRuntime> }
          │
          ▼ build_boarding_graph_from_deck_layout()     [crates/sc-core/src/v2/ship/boarding_graph.rs]
BoardingGraph {
  static topology (u64/u128), alien_style, alien_cells,
  blocked_edges_mask, phase_edges, semantic alien bitmasks
}
          │
          ▼ boarding_policy() -> effective_defense() -> step_boarding_combat_day()
          │   ├── active_neighbors(graph, cell, phase, allow_drill, breached_blocked_edges)
          │   ├── Alien hazard & finite-reserve spawner / immune escalation
          │   ├── Progressive Swarm breach healing (`breach_openness_bp: 10_000 -> 0`)
          │   ├── Force-transfer 0-drift casualties / Starweave single-source soul ledger
          │   └── Differentiated conclusion (Scrap / StarCharts / RelicFoM / RiftPurge / VisceralSample / NeuralKill)
          │
          ▼ projection.rs (SeatView, fog-masked art_asset!) + diff_seat_views
          ├── crates/sc-cli/src/render.rs (full headless parity)
          └── web/js/ship_deck_svg.js + ship_cutaway_tabs_ui.js (5 hull themes + alien .webp tiles)
```

### 2.2 Persistent Data Contracts (`#[serde(default)]` on ALL new fields!)

#### A. `crates/sc-core/src/v2/ship/layout.rs`
```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum HullArchitectureStyle {
    #[default]
    ImperialModular,
    IronfangScrap,
    StarweaveCrystal,
    SilicantForge,
    InversewakeRift,
    VoidOrganism,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlienCellKind {
    // IronfangScrap (铁牙废土拼焊窝棚)
    IronfangShantyWarren,    // 乱搭铁皮窝棚
    IronfangJunkBarricade,   // 焊死废料障巷
    IronfangSlagBoiler,      // 土法沸渣锅炉（<=3000bp 一次性炸膛）
    IronfangFungalBilge,     // 底舱孢子菌槽（有限储备刷兵）
    IronfangWarbossThrone,   // 酋长废铁王座（1日斩首瓦解）
    // StarweaveCrystal (织星晶骨曲廊)
    StarweaveCrystalGallery, // 晶骨折光曲廊
    StarweaveResonancePrism, // 共鸣棱柱中枢（2跳晶骨防御网络）
    StarweaveSoulSanctum,    // 魂火圣殿（意志护盾 & 保魂撤离）
    StarweaveSailHeart,      // 星帆聚能根核
    StarweaveSpireBridge,    // 共鸣尖塔舰桥
    // SilicantForge (硅枢无氧熔炉圣殿)
    SilicantVacuumFoundry,   // 无氧锻造工坊（供电时有限自修哨戒/义体）
    SilicantInductionFurnace,// 感应熔炉能源轴
    SilicantCoolantConduit,  // 熔融钠冷管廊
    SilicantRelicVault,      // 古纪元蓝图圣柜
    SilicantCogNexus,        // 圣铸逻辑中枢
    // InversewakeRift (裂隙亚空间畸变回廊)
    InversewakeEntropyHall,  // 裂隙熵蚀回廊
    InversewakePhaseGate,    // 三相位折叠门舱
    InversewakeBoneAltar,    // 哀嚎骨坛核心（有限阵亡反哺）
    InversewakeRiftWell,     // 畸变裂隙井
    InversewakeWhisperHelm,  // 低语骨骸舰桥
    // VoidOrganism (噬星虫潮活体生物巨兽)
    SwarmChitinWall,         // 穿孔甲壳体壁
    SwarmVascularArtery,     // 搏动大动脉（跨层高速血管）
    SwarmDigestiveCavity,    // 强酸消化胃囊
    SwarmAcidSac,            // 高压喷酸生物囊
    SwarmImmuneNode,         // 活体免疫吞噬结（有限免疫储备 + Medium 神经核护盾）
    SwarmBioPlasmaHeart,     // 生物等离子搏动囊
    SwarmSynapticNucleus,    // 深核生物电主神经节（NeuralKill 终极目标）
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PhaseEdge {
    pub a: CellId,
    pub b: CellId,
    /// Open when `((step + phase_offset) / 3) % 3 == open_phase`.
    pub open_phase: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlienLayout {
    pub style: HullArchitectureStyle,
    #[serde(default = "default_alien_gen_rev")]
    pub generator_rev: u16,
    /// Indexed strictly by `CellId as usize` (`6 / 18 / 36 / 60`).
    pub cells: Vec<AlienCellKind>,
    /// Canonical undirected `(min_c, max_c)` scrap/chitin barricade edges (passable after breach or slow advance).
    #[serde(default)]
    pub blocked_edges: Vec<(CellId, CellId)>,
    /// Additive 3-phase Rift fold edges layered strictly ON TOP of the unbroken backbone tree `T`.
    #[serde(default)]
    pub phase_edges: Vec<PhaseEdge>,
    /// Deterministic phase offset `0..=2` for Inversewake 3-phase corridors.
    #[serde(default)]
    pub phase_offset: u8,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlienRuntime {
    /// True once this hull's lifetime `VisceralSample` / `RelicVault` extraction has been claimed (anti-replay!).
    #[serde(default)]
    pub sample_extracted: bool,
    /// Finite remaining internal reinforcement / immune organism reserve (NEVER infinite!).
    #[serde(default)]
    pub internal_reserve_heads: i64,
    /// Per-ship committed Starweave soul balance (`committed` quota owned by this ship; single source to prevent double-deduct!).
    #[serde(default)]
    pub starweave_soul_quota: i64,
    /// Boiler cells that have already undergone one-shot slag detonation.
    #[serde(default)]
    pub detonated_boilers: Vec<CellId>,
    /// Cumulative casualties harvested toward Inversewake altar echoes (integer remainder).
    #[serde(default)]
    pub altar_harvest_rem: i64,
}
```
- Add to `DeckLayout`: `#[serde(default)] pub alien: Option<AlienLayout>`
- Add to `ShipDeckRuntimeState`: `#[serde(default)] pub alien_runtime: Option<AlienRuntime>`

#### B. `crates/sc-core/src/v2/ship/boarding_graph.rs`
- Extend `InternalDefenseKind` with 8 alien/bio variants:
  - `ScrapJunkBarricade` (铁牙废料路障), `JuryRiggedFlakNest` (不吃电铆钉土炮巢)
  - `HardlightPrismWall` (织星硬光折光壁), `HarmonicDisruptorNode` (谐波震荡晶塔)
  - `MagneticForgeSeal` (硅枢电磁铸铁闸), `RailServoSentry` (导轨机仆哨戒)
  - `WailingBoneWard` (裂隙哀嚎骨刺结界)
  - `MuscularSphincterValve` (虫潮肌肉括约肌瓣膜), `AcidSporePolyp` (供血喷酸息肉囊)
- Extend `CellEffectiveDefense` with:
  - `pub hazard_loss_bp: u32` (daily environmental attrition before unit mitigation: vacuum, thermal, acid, entropy)
  - `pub hazard_label_zh: &'static str`
- Add `BoardingGraph::active_neighbors(cell, phase_idx, breached_blocked_edges, allow_vertical_drill) -> u64`:
  - Returns `T` + same-deck unblocked edges + shaft/artery edges + active `phase_edges` (`open_phase == phase_idx`) + optional drill edges.
  - Because backbone spanning tree `T` is NEVER in `blocked_edges` and NEVER gated by `phase_edges`, `active_neighbors` is **provably connected for every `(style, seed, phase_idx)`**!

#### C. `crates/sc-core/src/v2/boarding_combat.rs` & `ground_warfare.rs`
- Extend `SabotageTarget` with `VisceralSample` (活体器官采样 / 圣柜窃取 — maps cleanly to `SwarmImmuneNode | SwarmBioPlasmaHeart` on `VoidOrganism`, `SilicantRelicVault` on `SilicantForge`, `StarweaveSoulSanctum | StarweaveSpireBridge` on `StarweaveCrystal`, falling back to `EnergyPool` on human hulls).
- Add 2 non-human living bio-immune organisms to `GroundUnitKind` (with `is_non_human = true`, unrecruitable by humans, corridor-only, immune to vacuum/acid):
  - `SwarmPhagocyteSwarm`（溶蚀白胞虫群：高数量轻甲蜂群，早期免疫应答）
  - `SwarmAntibodyStalker`（骨刃抗体猎手：高破甲近战精英免疫兽，中后期沿大动脉围剿）
- Add `boarding_policy(world, attacker_polity, target_ship_id, plan) -> Result<BoardingPermit, CoreError>` (single authoritative gate called by `launch_boarding_assault_with_plan`, `set_boarding_mission_plan`, `dispatch_boarding_wave`, and terminal capture commit!):
  - `VoidOrganism`: rejects `HullClass::Corvette` / `Destroyer` (too small to enter); rejects `CaptureHull`; permits `SabotageSpecial { target: VisceralSample | EnergyPool | EngineRoom }`, `DestroyShip`, `DelayPinning`.
  - `InversewakeRift` & `StarweaveCrystal` & `IronfangScrap`: `CaptureHull` is permitted as **"夺舰清剿/拆解攻克"**, EXCEPT on victory:
    - `IronfangScrap` -> auto-scraps hull via `finalize_ship_removal` for registered scrap/material spoils + thruster test sample (never pollutes human fleet registry);
    - `StarweaveCrystal` -> crystal resonance lock destroys hull cleanly via `finalize_ship_removal` while awarding star-chart discovery (`+3` unexplored outer systems) + superconductive/fire-control R&D sample;
    - `InversewakeRift` -> sanctified purge destroys hull via `finalize_ship_removal`, drains `450` Inversewake `ecological_stock`, awards `+600 bp` war score & `+1` deep-space anomaly sample;
    - `SilicantForge` -> awards relic material + `+300` material/process `FoM` research breakthrough sample and scraps/disassembles the non-human hull cleanly (`0` human cohort drift!).
    *(This cleanly resolves the `can_capture_hull` ambiguity: humans NEVER end up piloting non-human 0-crew alien hulls with broken human cohort invariants, while `CaptureHull` against Wild Factions remains a deeply rewarding "storm & strip/purge the flagship" mission!)*
- Add lightweight per-campaign state on `ShipBoardingCampaign` (all `#[serde(default)]`):
  - `pub breach_openness_bp: BTreeMap<u8, u16>` (VoidOrganism progressive healing `10_000 -> 0`; `0` = sealed)
  - `pub sample_carrier_cell: Option<u8>` & `pub sample_carrying_polity: Option<PolityId>` (physical sample carried by surviving attacker slice in that cell until extracted to friendly ship!)
  - `pub immune_escalation_bp: u16` (`0..=10_000`)
  - `pub current_rift_phase: u8` (`0..=2`)
  - `pub breached_blocked_edges: Vec<(u8, u8)>` (Ironfang junk walls blasted open during this battle)
  - `pub unit_hazard_rem: BTreeMap<(u8, String), u32>` (exact integer remainder for environmental hazard attrition)

---

## 3. Five-Faction Asymmetric Algorithms & Conservation Proofs

### 3.1 Exact Pure-Integer Formulas (All `i128`, `B = 10_000`, `0` Floats)

1. **`IronfangScrap`（铁牙废土拼焊窝棚）**:
   - **Generation**: Spanning tree `T` + `35%` sorted extra edges via `DetRng(world_seed, ship_id, gen_rev)`; `25%` of non-tree extra edges become `blocked_edges` (junk walls); cells assigned `45% ShantyWarren / 20% JunkBarricade / 20% SlagBoiler / 15% FungalBilge` + 1 `WarbossThrone` (replacing Citadel). `internal_reserve_heads = Small: 0 / Medium: 1_800 / Capital: 3_600`.
   - **Defenses**: `ScrapJunkBarricade` (`advance_rate_bp = 5_000`, lifted to `9_000` for `VoidBreacher`/`SubterraneanSapper`; once worn to `0`, edge joins `breached_blocked_edges`); `JuryRiggedFlakNest` (`def +1_600 bp`, `ap +1_800 bp`, **ignores `!is_powered`**; `SubterraneanSapper` halves its bonus and deals `2×` wear).
   - **SlagBoiler One-Shot Explosion**: When a `SlagBoiler` cell's `cell_hp_bp <= 3_000` (or first contested/sabotaged) and not in `detonated_boilers`: mark detonated, inflict `1_600 bp` (`16%`) blast casualties to all slices in cell & `500 bp` (`5%`) to adjacent cells (`ExoHazmatRanger` halved, via `force_transfer` -> `0` drift), and cap target ship `effective_thrust_bp <= 3_500`.
   - **FungalBilge Finite Spawn**: Every 2 days (`days_elapsed % 2 == 0`), each unseized `FungalBilge` pulls `min(300, internal_reserve_heads)` `IronfangMob` (`is_non_human = true`).
   - **Decapitation Rout**: Holding `WarbossThrone` uncontested for **`1` day** (instead of 3) triggers immediate victory & scrap disassembly!
   - **Intel**: `IronfangScrap` NEVER writes to `ship_intel.class_intel` (per-ship `ship_intel_delta` only; never sends `unique_hull_topology_seed` to client!).

2. **`StarweaveCrystal`（织星晶骨曲廊古舟）**:
   - **Generation**: Graceful long crystal galleries + 1 `ResonancePrism` per 9 cells (min 1 on Small, 2 on Medium, 4 on Capital) + 1 `SoulSanctum` + `SailHeart` + `SpireBridge`.
   - **Resonance Network (`k` intact unseized prisms within 2 crystal hops)**:
     - `defender_mult_bp = 10_000 + 1_600 * min(k, 3)`
     - `advance_rate_bp = 10_000 - 800 * min(k, 3)`
     - `SubterraneanSapper` & `VoidBreacher` deal `2×` progress/wear against `ResonancePrism` (`HardlightPrismWall` / `HarmonicDisruptorNode` immediately power down if `SailHeart` is sabotaged!).
   - **Single-Source `18,000` Soul Conservation Proof**:
     - When `spawn_wild_fleet` spawns a Starweave ship with soul cost `S` (`Corvette: 600`, `Cruiser: 1_000`, `Battleship: 2_000`), `ecological_stock` (`free`) `-= S`, `starweave_souls_committed += S`, and `alien_runtime.starweave_soul_quota = S`.
     - During boarding, each `d` Starweave defender casualties deducts `soul_loss = min(d, alien_runtime.starweave_soul_quota)` from `starweave_soul_quota`, shifting `starweave_souls_committed -= soul_loss` and `starweave_souls_lost += soul_loss`.
     - When the ship is later destroyed or disassembles via `finalize_ship_removal`, ONLY the remaining `alien_runtime.starweave_soul_quota` is shifted `committed -> lost` (and `quota = 0`)!
     - If Starweave withdraws/decommissions cleanly (`execute_starweave_withdrawal`), remaining `quota` returns `committed -> free`!
     - Therefore at EVERY tick: `Δ(free + committed + lost) == 0` identically (`18,000` exact invariant!).

3. **`SilicantForge`（硅枢无氧熔炉圣殿）**:
   - **Generation**: Central `CogNexus` + vertical `ServiceTrunk` + concentric `VacuumFoundry` & `CoolantConduit` rings + deep `RelicVault` + `InductionFurnace` power nodes. `internal_reserve_heads = Small: 0 / Medium: 1_200 / Capital: 2_400`.
   - **Power-Coupled Vacuum + Thermal Hazard**:
     - Let `p ∈ [0, 10_000]` = ratio of intact unseized `InductionFurnace` cells (`0` if `weapon_gear == Offline0`).
     - `defender_mult_bp = 10_000 + (4_200 * p) / 10_000` (from `MagneticForgeSeal` + `RailServoSentry`).
     - `hazard_loss_bp = 200 + (650 * p) / 10_000` (base `2%` hard-vacuum + up to `+6.5%` molten furnace thermal radiation; `ExoHazmatRanger` takes `1/4x`, `GenePaladin` takes `1/3x`, Silicant units immune!).
     - Cutting `InductionFurnace` immediately drops `p -> 0` (disabling `RailServoSentry`, `VacuumFoundry` self-repair, and thermal burn, leaving only base `200 bp` vacuum!).
   - **RelicVault Heist**: `SabotageSpecial { target: VisceralSample }` targets `RelicVault` (2d uncontested decode -> extract -> awards `+300` material/process `FoM` breakthrough sample once per hull!).

4. **`InversewakeRift`（裂隙亚空间畸变回廊）**:
   - **Generation**: Fixed spanning tree `T` (`EntropyHall` / `RiftWell` / `WhisperHelm` / `BoneAltar`) + 3 sets of additive `phase_edges` (`open_phase ∈ {0, 1, 2}`). `internal_reserve_heads = Small: 0 / Medium: 1_200 / Capital: 2_400`.
   - **Predictable 3-Phase Corridors**:
     - `phase(d) = ((d + phase_offset) / 3) % 3`.
     - Active edges = `T ∪ {e | e.open_phase == phase(d)}`. Shortcut transit rate `14_500 bp`, base entropy hall `7_500 bp`.
     - Movement commits strictly on departure (never teleports/traps mid-move when phase rotates!).
   - **Entropy Hazard & `GenePaladin` Counter**:
     - `hazard_loss_bp = 650` (`6.5%` entropy attrition + `-2_000 bp` morale); `GenePaladin` cuts hazard to `200 bp` and nullifies morale debuff in its cell!
     - `BoneAltar`: every `500` cumulative cell casualties on the hull spawns `min(200, internal_reserve_heads)` `InverseHushZealot` (`is_non_human = true`).

5. **`VoidOrganism`（噬星虫潮活体生物巨兽 — 选项 2A）**:
   - **Eligibility**: `HullClass::Cruiser` (2 decks `z=[1,0]`, 18 cells: 表皮甲壳层 / 体腔脏器层) & `HullClass::Battleship` (3 decks `z=[1,0,-1]`, 36 cells: 表皮甲壳层 / 体腔脏器层 / 深核神经脉管层). `Corvette` denied; `CaptureHull` strictly denied!
   - **Anatomy & Protected Core Gate**:
     - `SwarmChitinWall` (outer breach ring), `SwarmVascularArtery` (vertical high-speed shafts `13_500 bp`), `SwarmDigestiveCavity` & `SwarmAcidSac` (acid hazard chambers), `SwarmImmuneNode` (2 on Medium, 4 on Capital), `SwarmBioPlasmaHeart` (1 on Medium, 2 on Capital — enclosed core on Capital), `SwarmSynapticNucleus` (deepest core!).
     - **Medium Core Guard**: On Medium 18-cell cruisers (which have 0 enclosed cores), `NeuralKill` (`DestroyShip`) requires **at least 1 `SwarmImmuneNode` destroyed/seized first** before rigging charges on `SwarmSynapticNucleus`!
   - **Living Immune Escalation (Finite Reserve!)**:
     - `internal_reserve_heads = Medium: 3_600 / Capital: 7_200` (finite per-hull organism reserve!).
     - Let `t = days_elapsed` since `Established`, `d = count of seized/damaged organs`:
       - `immune_bp = min(10_000, 350 * t + 900 * d)`
       - `acid_bp = 500 + (1_100 * immune_bp) / 10_000` (`ExoHazmatRanger` takes `1/4x`, `GenePaladin` takes `1/3x`)
       - `heal_bp = 900 + (900 * immune_bp) / 10_000` (breach closure rate: ~`6–10` days unmanned, halved while friendly troops occupy the breach cell!)
     - Every 2 days, intact unseized `SwarmImmuneNode`s draw from `internal_reserve_heads`:
       - `immune_bp < 4_000`: spawns `SwarmPhagocyteSwarm` (up to `450`/node);
       - `immune_bp >= 4_000`: spawns `SwarmAntibodyStalker` (`220`/node) + `SwarmPhagocyteSwarm` (`250`/node), racing along `SwarmVascularArtery` toward sample carriers / deep-core teams!
   - **Progressive Breach Healing & Emergency Re-Cut**:
     - Each entry breach starts at `breach_openness_bp[c] = 10_000`.
     - Daily: `drain = if attacker_in_cell { heal_bp / 2 } else { heal_bp }`; `openness = openness.saturating_sub(drain)`.
     - While `openness > 0`, entry/reinforcement/extraction works normally. At `openness == 0`, breach is **healed shut** (blocks external waves & extraction until re-cut!).
     - If in `Extracting` with ALL breaches healed shut (`openness == 0`), an attacker squad at any exposed `SwarmChitinWall` cell automatically spends `1` day executing **内壁强切逃生** (`15%` casualty toll via `force_transfer`, reopening `openness = 4_500`) so trapped squads never deadlock infinitely!
   - **Mission 1 — `VisceralSample` (`SabotageSpecial { target: VisceralSample }`)**:
     - Hold an intact `SwarmBioPlasmaHeart` or `SwarmImmuneNode` uncontested for `2` days -> marks `sample_carrier_cell = Some(cid)` & transitions to `Extracting` (sample moves with the squad; if that squad is wiped out before extracting, sample is LOST!).
     - Upon safe extraction of `>= 1` surviving trooper to a friendly ship (and `!alien_runtime.sample_extracted`):
       - Atomically sets `alien_runtime.sample_extracted = true` (strictly once per hull lifetime!);
       - Calls `combat_intel::record_bio_excision_sample(world, polity_id, hull_class)`:
         - `raw = Medium ? 550 : 1_050` bp
         - Per-polity crisis cumulative cap `2_800 bp` (stored on `EnemyCombatIntel::bio_excision_bonus_bp`), `act_cap = Act1(<4000): 4_600 / Act2(<7500): 8_000 / Act3: 0` (allows daring Act-1 raids to genuinely accelerate crossing the `4_000 bp` Act-2 milestone without trivializing `10_000 bp`!), propagating cleanly through existing `TradePact` intel sharing!
   - **Mission 2 — `NeuralKill` (`DestroyShip`)**:
     - Hold `SwarmSynapticNucleus` uncontested for `2` days (after >=1 `SwarmImmuneNode` cleared on Medium) -> sets `demo_fuse_days = Some(2)` & enters `Extracting` -> on detonation, kills the entire Bio-Leviathan cleanly via `destroy_boarded_ship_cleanly` (`finalize_ship_removal`, `0` drift!).

### 3.2 Wild Faction Capital Flagships (`wild_factions.rs`)
- Upgrade `spawn_wild_fleet` to take `(corvettes: u32, cruisers: u32, battleships: u32)` with `build_wild_ship_specs(kind, hull_class)`:
  - When a Wild Faction opens `ActiveInvasion` and has `0` living Battleships, if `ecological_stock >= 2 * cruiser_cost` (and for Starweave, after reserving `2_000` soul quota cleanly!), spawn **1 iconic 3-deck 36-cell Flagship**:
    - 铁牙：`铁牙孢子战帮·废土拼铁巨无霸`
    - 织星：`织星古舟遗裔·星辉古舟圣舰`
    - 硅枢：`硅枢铸炉修会·圣铸移动矿母`
    - 裂隙：`裂隙熵蚀战团·熵蚀裂隙巨舰`
  - Flagship specs scale cleanly from Cruiser (`18_500 / 10_000` HP & firepower, `2.0x` mass, `7_500 / 10_000` accel) — epic boarding targets without breaking Y045 7-civ survival!

---

## 4. Visual-First Offline `.webp` Art Pack & SVG Architecture

### 4.1 25 Bespoke Original `.webp` Assets (`web/assets/ship_designer/alien/`)
All generated offline via `image-generator` subagents, converted to crisp `.webp` (`<= 45KB` each), strict top-down orthographic blueprint projection, consistent lighting, **ZERO baked text**, **subdued center contrast** so red/blue troop dots & elite icons remain crystal-clear:
- **5 Hull Backdrops (`1024×1024` `.webp`)**:
  1. `bg_ironfang_hulk.webp` — jagged scrap-welded rusted orange/gunmetal hulk silhouette
  2. `bg_starweave_ark.webp` — graceful crescent ivory/opalescent crystal-wing vessel silhouette
  3. `bg_silicant_forge.webp` — stepped obsidian/brass cathedral foundry barge silhouette
  4. `bg_inversewake_rift.webp` — jagged violet-black split-monolith warped warship silhouette
  5. `bg_voidswarm_bio.webp` — organic crimson-violet segmented space leviathan carapace & rib silhouette
- **20 Distinct Compartment/Organ Tiles (`512×512` `.webp`, 4 per faction)**:
  - Ironfang: `tile_ironfang_shanty.webp`, `tile_ironfang_barricade.webp`, `tile_ironfang_boiler.webp`, `tile_ironfang_fungal_throne.webp`
  - Starweave: `tile_starweave_gallery.webp`, `tile_starweave_prism.webp`, `tile_starweave_sanctum.webp`, `tile_starweave_spire.webp`
  - Silicant: `tile_silicant_foundry.webp`, `tile_silicant_furnace.webp`, `tile_silicant_vault.webp`, `tile_silicant_nexus.webp`
  - Inversewake: `tile_inversewake_hall.webp`, `tile_inversewake_gate.webp`, `tile_inversewake_altar.webp`, `tile_inversewake_helm.webp`
  - VoidSwarm: `tile_swarm_chitin_artery.webp`, `tile_swarm_stomach_acid.webp`, `tile_swarm_immune_node.webp`, `tile_swarm_ganglion_heart.webp`

### 4.2 Zero-Leak Fog-of-War & Alien SVG Rendering (`projection.rs` + `ship_deck_svg.js` + `ship_cutaway_tabs_ui.js`)
- **`SeatView` Projection (`ViewCutawayCell` & `ViewBoardingCampaign`)**:
  - `ViewBoardingCampaign` adds: `architecture_style`, `style_label_zh`, `deck_layer_labels_zh` (e.g. Swarm: `["表皮甲壳层", "体腔脏器层", "深核神经脉管层"]`), `immune_escalation_pct`, `breach_openness_pct_by_cell`, `active_rift_fold_edges: Vec<(u8, u8)>`, `sample_carrier_cell: Option<u8>`, `sample_extracted: bool`, `can_capture_hull: bool`.
  - `ViewCutawayCell` adds: `art_asset: Option<String>` (STRICTLY `None` when `intel_state == "fog_unknown"` so unknown cells NEVER leak alien organ identity via asset URL!), `hazard_label_zh`, `hazard_loss_bp`, `alien_kind_label_zh`.
- **`ship_deck_svg.js`**:
  - Switches SVG backdrop, frame stroke, and palette by `architecture_style`;
  - Draws Ironfang orange-rust `blocked_edges` junk barricades, Inversewake pulsing purple dashed `active_rift_fold_edges`, Swarm green/red breach healing arc gauges, and sample-carrier gold `🧬` beacon!
- **`ship_cutaway_tabs_ui.js`**:
  - Dynamically hides `CaptureHull` button on `VoidOrganism` (displaying `🧬 活体器官采样` + `☠ 深核神经斩首` + `⛓ 牵制缠斗`), shows Swarm immune escalation meter & breach healing warning, and shows Rift 3-phase countdown badge (`相位 2/3 · 2日后折叠`).

---

## 5. Open Risks Flagged for Stage 5 Red-Team Review

1. **100-Year Performance Headroom (`417.51s` vs `420s`, `P95 = 12.49ms` vs `12.0ms`)**: Adding `ship_deck_states` for wild/swarm ships AND running daily boarding against Bio-Leviathans during Act 1–2 MUST NOT push runtime above `420s`. We need concrete hotspot profiling + elimination in `step_day_v2` (not just "O(active) assumption") to bring BOTH runtime `<= 405s` and `P95 <= 11.5ms`!
2. **Swarm Boarding Suppression Interaction**: Does `boarding_suppression_modifiers` stop human coalition fleets from accidentally killing a `BioLeviathan` via gunfire while a `VisceralSample` squad is inside, WITHOUT letting a 200-man suicide pod freeze the entire Swarm war?
3. **Sample Carrier Slice Split / Death / Extraction Edge Cases**: When `sample_carrier_cell` has multiple attacker slices and takes casualties or moves into two adjacent cells, how is sample ownership tracked cleanly so it never clones or silently vanishes?
4. **Old Save Migration & Concurrent Active Campaigns**: Ensuring old SQLite saves with existing wild ships (without `ship_deck_states`) migrate safely on first write without breaking `ship_cohorts` or active boarding cell indices.
5. **AI Boarding of Void Swarm Bio-Leviathans**: How should human AI decide when to launch `VisceralSample` vs `DestroyShip` on Swarm Cruiser/Battleship hulls so real Bio-Excision raids actually occur in 100-year benchmarks without bleeding human armies dry?
