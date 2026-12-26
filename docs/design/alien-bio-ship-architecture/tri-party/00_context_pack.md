# Context Pack (`00_context_pack.md`): Asymmetric Non-Human & Living Bio-Ship Interior Architectures for StarCompany V2

> **Grounded Commit**: `7e85b0198811c3867652d0dfa81696191580526d`
> **Active Mode**: `standard` (`2 waves: draft:medium + review:high | lit=off | review=on | proposal=off | save=dir`)
> **Strict Rule**: Pure factual problem statement, verified codebase facts, and user-approved constraints ONLY. Zero pre-baked architecture prescriptions.

---

## 1. Problem Statement & Target Player Experience

StarCompany V2 currently features a 3D multi-deck ship architecture (`crates/sc-core/src/v2/ship/`) and a 3D multi-deck spatial boarding engine (`crates/sc-core/src/v2/boarding_combat.rs`) with 4 boarding mission plans (`CaptureHull`, `SabotageSpecial`, `DestroyShip`, `DelayPinning`), ship interior intel fog-of-war (`ship_intel.rs`), unified internal defenses (`effective_defense()`), and an orthographic SVG blueprint + cutaway UI (`web/js/ship_deck_svg.js`, `web/js/ship_cutaway_tabs_ui.js`) backed by 28 offline `.webp` art tiles for human imperial ships.

**Current Gameplay & Aesthetic Gap**:
1. **Wild Deep-Space Faction Ships Lack Real Multi-Deck Interior Identity**:
   - The 4 original Wild Deep-Space Factions (`ironfang_holds` 铁牙孢子战帮, `starweave_court` 织星古舟遗裔, `silicant_concord` 硅枢铸炉修会, `inversewake_covenant` 裂隙熵蚀战团) currently only spawn `Corvette` and `Cruiser` ships (`wild_factions.rs:767-805`) with **no `ShipDeckRuntimeState` (`ship_deck_states` empty)**, causing boarding campaigns to fall back to generic human `LegacyTopologyV1` layouts with human compartments (`CitadelBridge`, `BlastBulkheadDoor`, `AutoSentryTurret`).
   - Wild factions also lack Capital-tier (3-deck, 36-cell) flagship/warhulk hulls during major invasions (`ActiveInvasion`), depriving players of iconic large-hull boarding battles against wild factions.
2. **Void Bio-Swarm Large/Giant Bio-Ships Are Currently Unboardable (`can_be_boarded: false`)**:
   - In `wild_factions.rs:71-77`, `VOID_SWARM_POLITY_ID` sets `can_be_boarded: false, can_capture_hull: false`.
   - Yet in `void_swarm.rs`, Void Swarm spawns 3 biological castes (`Corvette` 噬星撕裂战虫, `Cruiser` 酸蚀喷吐巨虫, `Battleship` 噬星母巢巨兽), where Medium/Capital bio-organisms are massive living space creatures.
3. **User's Explicit Product Vision & Approved Choices**:
   - **Strong faction differentiation & freshness**: Boarding each non-human faction MUST feel mechanically and visually distinct from human federal/imperial modular warships:
     - **铁牙孢子战帮 (`ironfang_holds`)**: Chaotic, wasteland-punk scrap-welded shanty interiors (improvised huts/shacks cobbled onto wrecked frames, junk barriers, improvised boilers/hazards, unpredictable non-uniform layout).
     - **织星古舟遗裔 (`starweave_court`)**: Distinctive ethereal/alien interior spaces completely unlike bolted metal industrial ships, aligned with their fragile elite profile and strictly conserved `18,000` non-renewable soul pool.
     - **硅枢铸炉修会 (`silicant_concord`)**: Distinct machine-monastery / vacuum-forge / relic-vault interiors contrasting with human ships.
     - **裂隙熵蚀战团 (`inversewake_covenant`)**: Distinct subspace-warped / entropy-corrupted interiors contrasting with human ships.
     - **深空噬星虫潮 (`void_swarm`) Large/Giant Bio-Ships**: Each giant Swarm vessel IS a colossal living organism; boarding one means penetrating into **internal organs, vascular tracts, digestive/acid cavities, and a living immune system**!
   - **User-Approved Decision 1 (Visuals)**: Generate bespoke offline original `.webp` art assets (`web/assets/ship_designer/alien/`) to match the 28 human ship designer `.webp` assets — keeping the UI visual-first (minimal text, rich imagery, clear tactical readability in `ship_deck_svg.js` + `ship_cutaway_tabs_ui.js`).
   - **User-Approved Decision 2 (Void Swarm Boarding Policy = Option A)**: Void Swarm Medium/Capital bio-ships (`Cruiser` & `Battleship`) become boardable strictly as **high-risk, high-reward special-ops missions** — **NEVER capturable by humans (`can_capture_hull: false`)**. Instead, human boarders can:
     1. Conduct **Visceral Organ Excision / Sample Extraction** (accelerating galactic `VoidSwarm` `WeaknessAutopsy` progress in `combat_intel.rs` during Act 1–2!), or
     2. Conduct **Internal Neural/Core Kill (`DestroyShip`)** to kill massive Bio-Leviathans from the inside out, under living biological threats (immune response, acid/digestive hazards, living breach-healing closure).

---

## 2. Measured Baseline & Verified Codebase Constraints (`7e85b01`)

### 2.1 Existing Exact Data Contracts
- **Multi-Deck 3D Ship Architecture (`crates/sc-core/src/v2/ship/layout.rs`)**:
  - `BlockChassisTier`: `Small` (1 deck `z=[0]`, 6 cells, 0 core, 22 exposed faces), `Medium` (2 decks `[1,0]`, 18 cells, 0 core, 42 faces), `Capital` (3 decks `[1,0,-1]`, 36 cells, 2 enclosed core cells, 66 faces), `Titan` (4 decks `[1,0,-1,-2]`, 60 cells, 6 core, 94 faces).
  - `DeckLayout`: `schema_version`, `chassis`, `legacy_topology_v1`, `blocks: Vec<DeckBlockPlacement>`, `surface_mounts: BTreeMap<FaceId, SurfaceMountKind>`, `external_mounts: BTreeMap<FaceId, ExternalMountKind>`, `reinforce_steel_girders`, `keel_material`, `material_family`, `process_id`.
  - `FixedCompartment`: `EngineRoom { is_auxiliary_backup }`, `EnergyPool`, `ThermalChamber`, `OrdnanceMagazine`, `CitadelBridge`, `ServiceTrunk`, `SpaceBay { shell: SpaceBayShell, fitout: Option<FitOutKind>, spin_grav_ring: bool }`, `SealedLegacyVoid`.
  - `ShipDeckRuntimeState` (stored in `world.assets.ship_deck_states`): `layout`, `cell_hp_bp: Vec<u16>`, `face_hp_bp`, `mount_hp_bp`, `shield_pool_milli`, `max_shield_pool_milli`, `cell_ordnance_milli`, `cell_cohorts`, `depressurized_blocks`, `cooked_off_cells`, `breached_entry_cells`, `dirty_networks`, `weapon_gear: PowerHeatGear`, `shield_online`, `power_available_bp`, `cooling_available_bp`, `mobility: MobilityState`, `system_groups`, `recent_hit_events`.
- **3D Boarding Graph & Unified Internal Defenses (`crates/sc-core/src/v2/ship/boarding_graph.rs`)**:
  - `BoardingGraph`: bitmask-based `u64` (60 cells) / `u128` (94 faces), `adj_same_deck`, `adj_service_shaft`, `adj_bulkhead_vertical`, semantic masks (`citadel_mask`, `engine_mask`, `energy_pool_mask`, `magazine_mask`, `service_trunk_mask`, `barracks_mask`, `hospital_mask`, `hangar_mask`, `honeycomb_mask`, `open_bay_mask`, `civilian_accessible_mask`, `space_bay_mask`, `ventable_mask`).
  - `InternalDefenseKind`: currently `BlastBulkheadDoor`, `AutoSentryTurret`, `HeavyCorridorCannon`, `VentValve`.
  - `ShipInternalDefenseState`: sparse per-ship overrides (`door_hp_bp`, `turret_hp_bp`, `heavy_cannon_hp_bp`, `vented_disable_days`).
  - `effective_defense()` is the SINGLE authoritative evaluator shared by corridor combat math and `SeatView` projection.
- **Boarding Combat & Intel (`crates/sc-core/src/v2/boarding_combat.rs`, `ship_intel.rs`)**:
  - `BoardingPhase`: `Approaching -> Established -> Extracting -> Closed`.
  - `BoardingMissionPlan`: `CaptureHull`, `SabotageSpecial { target: SabotageTarget }`, `DestroyShip`, `DelayPinning`.
  - `ShipIntelBook`: sparse `public_intel`, `class_intel` (keyed by `(PolityId, BlueprintId, skeleton_rev)`), `ship_intel_delta` (keyed by `(PolityId, ShipId)`). Strict `vtruth` zero-cheat invariance tested.
  - Zero-mirror population conservation (`force_transfer.rs` + `ship_cohorts.rs`): ALL human detached slices live ONLY in `active_boardings.{pending_waves, attacker_by_cell}` or `active_campaigns.attacker_slices`, and ALL ship deletions route through `finalize_ship_removal`. Non-human wild/swarm units MUST use `is_non_human = true` and NEVER touch human `PlanetPopPool` or `ship_cohorts`.
- **Wild Factions, Void Swarm & Combat Intel (`wild_factions.rs`, `void_swarm.rs`, `combat_intel.rs`)**:
  - `wild_factions.rs`: `FactionCombatCapabilities`, `wild_ship_garrison_units(kind, hull_class)`, `spawn_wild_fleet`, `Starweave` strict `18,000 = free + committed + lost` soul conservation, `CrisisDirector` 4 half-slots.
  - `void_swarm.rs`: 3 biological castes (`Corvette` 撕裂战虫, `Cruiser` 酸蚀喷吐巨虫, `Battleship` 噬星母巢巨兽), `VOID_SWARM_POLITY_ID`, 3-Act crisis arc (Act 1 45% kin / 55% thm -> Act 3 200% thm cauterizer at 100% autopsy).
  - `combat_intel.rs`: `EnemyCombatIntel` (`intel_depth_bp: 0..=10_000`, `wreckage_samples`, `last_milestone_bp` at `4000 / 7500 / 10000`).
- **19 Ground/Boarding Unit Branches (`ground_warfare.rs`)**:
  - 7 Human branches (`LineInfantry`, `VoidBreacher`, `MechanizedArmor`, `SiegeArtillery`, `SubterraneanSapper`, `ExoHazmatRanger`, `GenePaladin`) + 3 signature branches per Wild Faction (12 wild branches). Note `MechanizedArmor` & `SiegeArtillery` cannot deploy inside `ShipCorridorZeroG`.
- **Frontend Rendering (`web/js/ship_deck_svg.js`, `web/js/ship_cutaway_tabs_ui.js`)**:
  - Pure view layer: ZERO gameplay/physics/geometry math in JS. `morphHtml` patching only. `renderMultiDeckBlueprintSvg` already renders `geometry`, `layout`, `runtime`, `boarding` (fog-of-war, troop dots, elite icons, internal defenses, breach badges, deck elevator).

### 2.2 Performance & Quality Baseline (`7e85b01`)
- **Workspace Tests**: 303 passed, 0 failed, 0 warnings.
- **Determinism**: `0 HashMap/HashSet`, `0 f32/f64` in simulation logic; 1-thread vs multi-thread bit-exact verified.
- **100-Year (36,000-Day) 7-Civ Benchmark on Apple M1 Max (`--release`)**:
  - Runtime: `417.51s` (hard ceiling `<= 420s` — **tight headroom! Daily tick overhead added by this feature MUST be near-zero on quiet days (`O(active_boardings)` only!) and should ideally net-neutral or faster!**).
  - Daily tick latency: `P50 = 5.207ms`, `P95 = 12.490ms` (target `<= 12.0ms`).
  - Conservation: `0 mCr` money drift, `0 persons` human cohort drift.

---

## 3. Hard Requirements & Explicit Non-Goals

### Hard Requirements (Non-Negotiable)
1. **100% Pure-Integer Deterministic Multi-Core Rust**: Zero `HashMap`/`HashSet`, zero `f32`/`f64` in sim logic, `DetRng` only, bit-exact 1-thread vs multi-thread determinism.
2. **100% SFC Money Conservation (`0 mCr` drift) & `OriginCohort` Conservation (`0 persons` drift)**:
   - Non-human wild/swarm defenders & living immune-system organisms MUST use `is_non_human = true` and NEVER corrupt `PlanetPopPool` or human `ship_cohorts`.
   - Void Swarm ships MUST maintain `can_capture_hull: false` (human troops trapped inside a self-healing Swarm hull or killed on detonation settle strictly via `force_transfer::apply_losses_to_detached_slices` & `finalize_ship_removal`).
   - Starweave `18,000 = free + committed + lost` soul invariant MUST remain exact even when Starweave ships have multi-deck layouts, Capital Arks, or boarding casualties/withdrawals!
   - Any material/credit/tech salvage spoils from alien ships MUST obey SFC (no minting `External` credits after `world.ledger.seal()` — salvage yields physical `ItemKey` materials, `FoM` / `WeaknessAutopsy` intel samples, or `Polity -> Corp` / `Treasury` zero-sum transfers only!).
3. **100% Original StarCompany In-Universe Terminology**: Zero external IP names anywhere in code, docs, tooltips, prompts, or asset names.
4. **Backward Save Compatibility**: Every new field on `DeckLayout`, `ShipDeckRuntimeState`, `ShipBoardingCampaign`, `ShipInternalDefenseState`, `V2RulesConfig`, etc., MUST use `#[serde(default)]` and keep old SQLite saves + all 303 existing tests passing cleanly.
5. **Single Authoritative Interface (Web UI + `sc-cli` Co-Evolution)**: Any new command fields, mission targets, spoils, or alien compartment/hazard metadata MUST be projected by Rust `SeatView` (`diff_seat_views` updated!) and surfaced in `crates/sc-cli/src/render.rs` with zero JS gameplay math.
6. **Zero Regression on 100-Year Benchmark Budgets**: Must NOT blow past `420s` wall-clock or break the Void Swarm 3-Act arc (e.g., Bio-Excision must meaningfully help Act 1–2 without letting a single 200-man suicide squad one-shot the entire Swarm crisis!).
7. **Visual-First Bespoke Art Pipeline**: Offline `.webp` tiles in `web/assets/ship_designer/alien/` rendered cleanly via `ship_deck_svg.js` with `decoding="sync"`, distinct per-faction hull silhouette & palette, and crisp fog-of-war / troop dot / elite icon / living-defense readability.

### Explicit Non-Goals
- Do NOT make wild/alien/bio hulls buildable in the human MegaCorp shipyard editor (players design human `ImperialModular` ships; alien/bio layouts are experienced through espionage, combat telemetry, multi-deck boarding raids, and post-raid salvage/dissection).
- Do NOT allow humans to capture and pilot Void Swarm living bio-ships or unpurified Inversewake Rift vessels.
- Do NOT duplicate `boarding_combat.rs` into separate engines per faction — extend ONE unified multi-deck `BoardingGraph` + `effective_defense()` + spatial boarding kernel cleanly with data-driven faction traits.
- Do NOT introduce new `SeatCommand`s unless strictly necessary; reuse existing `LaunchMarineBoardingAssault`, `SetBoardingMissionPlan`, `DispatchBoardingWave`, `TriggerBoardingEmergency`, `InfiltrateShipIntel`, and `BoardingMissionPlan` variants cleanly.

---

## 4. Required Deliverables from Each Designer (Stage 1)

1. **核心论点与边界裁剪**：最锋利的玩法与架构洞见（如何用统一数据驱动内核做出 5 种截然不同、绝非换皮的异质舰船与跳帮体验）+ 明确拒绝做什么以控制复杂度与性能。
2. **整体架构与模块契约**：精确数据结构扩展（`HullArchitectureStyle`、异质舱室/器官建模、异质防御设施、虫潮巨兽跳帮能力开关、野生旗舰生成与 `SeatView` / `ship_deck_svg.js` 契约）+ 模块边界图。
3. **五大势力差异化核心算法与正确性不变量**：
   - 精确说明 **铁牙废土拼焊窝棚**、**织星晶骨曲廊**、**硅枢无氧熔炉**、**裂隙畸变回廊**、**噬星虫潮活体巨兽（内脏 + 免疫系统 + 破口自愈 + 尸检采样/深核斩首）** 各自的拓扑生成、专属舱室/器官规则、反制兵种、AI 行为与终局战利品（含完整纯整数公式与 SFC / 魂火 / `OriginCohort` / `vtruth` 守恒证明）。
4. **关键风险、边界陷阱与逃生舱**：至少 6 个具体失效场景（含 `ClassIntel` 铁牙随机布局冲突、虫潮破口自愈把人封死引发人口漂移、织星魂火账本双扣、裂隙拓扑重排断图/死循环、活体器官采样过强秒破虫潮三幕弧线、百年压测性能/内存回归）及精确缓解方案。
5. **关键设计权衡与开放问题**：列出 3–5 个最关键的设计取舍点（供合并与 Stage 5 红队重点轰炸）。
6. **MVP 优先的分阶段落地路线与可量化验收指标**：含 Rust 引擎、`.webp` 离线美术资产清单与风格规范、前端 SVG/UI、单测与百年压测硬门禁。
