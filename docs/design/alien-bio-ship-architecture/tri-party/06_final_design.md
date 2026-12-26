# Final Hardened Architecture Specification (`06_final_design.md`): Asymmetric Non-Human Wild Faction & Living Void Bio-Swarm Ship Interior Architectures

> **Stage 6 · Hardened Production Design (Tri-Party Design `standard` Preset Complete)**
> **Parties**: Party A (`Host Agent`) + Party B (`Codex CLI · gpt-6.3-astra`, Wave 1 `effort=medium` 187.3s + Wave 2 `effort=high` 252.9s) | `lit=off | review=on | proposal=off | save=dir`
> **Grounded Baseline**: Commit `7e85b01` (`303/303` tests passing, `0` warnings, `417.51s` / `P95=12.490ms` 100-year bench on M1 Max)
> **Status**: **READY FOR USER SIGN-OFF & IMPLEMENTATION (`开干`)**

---

## 1. Review Closure Matrix (100% Closure of Party A & Codex Findings)

Every `BLOCKER`, `MAJOR`, and `MINOR` issue raised across [`05_review_party_a.md`](05_review_party_a.md) and [`05_review_codex.md`](05_review_codex.md) is explicitly resolved below.

| ID | Source | Severity | Issue Summary | Disposition | Concrete Hardened Resolution in §2–§6 |
|---|---|---|---|---|---|
| **B1 / PA-B3** | Codex + Party A | `BLOCKER` | Starweave `reconcile_starweave_souls` recomputed fixed ship costs (`500/1100/2200`) vs new `600/1000/2000`, double-charging casualties; `execute_starweave_withdrawal` doesn't delete ships so refunding on withdrawal mints free fleets; ship boarding garrison (`2000`) > ship soul quota (`1100`). | **Accepted & Fixed** | Keep exact existing soul costs (`Corvette=500, Destroyer=800, Cruiser=1_100, Battleship=2_200`). Make `AlienRuntime.starweave_soul_quota` the **single authoritative source** read by `reconcile_starweave_souls` (`wild_factions.rs:415`). Cap Starweave ship initial boarding defenders at `min(normal_garrison, starweave_soul_quota)`. Refund remaining `starweave_soul_quota` **strictly on real ship decommission/disband**, NEVER on fleet withdrawal (`execute_starweave_withdrawal` keeps ships alive and `committed`). On ship capture or destruction, remaining `quota` shifts cleanly `committed -> lost` (`quota = 0`). |
| **B2 / PA-B1** | Codex + Party A | `BLOCKER` | Registering `ShipDeckRuntimeState` on wild/swarm ships immediately triggers `regional_combat.rs:1383–1424` 7-step 3D penetration + premature `ship_deck_states.remove(ship_id)` before `finalize_ship_removal`, distorting space combat, dropping `starweave_soul_quota` early, and blowing the 420s perf cap. | **Accepted & Fixed** | Gate `regional_combat.rs:1383` explicitly on **`if deck_rt.layout.alien.is_none()`** (alien/swarm ships stay 100% on fast calibrated 5-region `FrozenShipSpecs` in space gunfire; `0.00 ms` extra space-gunfire cost!). Remove premature `ship_deck_states.remove(ship_id)` at `regional_combat.rs:1424` — ALL ship deletions extract `alien_runtime` state (remaining soul quota / salvage) and remove `ship_deck_states` strictly inside authoritative `force_transfer::finalize_ship_removal`! |
| **B3** | Codex | `BLOCKER` | `AlienLayout` didn't persist spanning tree `T` / kept edges (`base_edges`), so Ironfang's excluded 65% edges couldn't be distinguished from `blocked_edges`, and `boarding_combat.rs:4472–4505` / `graph.bfs_next_hop` still read raw adjacency arrays bypassing dynamic edges. | **Accepted & Fixed** | Persist canonical normalized **`base_edges: Vec<(CellId, CellId)>`** (infantry-passable spanning tree `T` + kept style edges; NEVER drill-only edges!), `blocked_edges`, and `phase_edges` on `AlienLayout`. Route **100% of graph consumers** (attacker BFS, defender BFS, extraction BFS, reinforcement entry, visibility, advance) through ONE unified `BoardingGraph::active_neighbors(cell, phase_idx, breached_blocked_edges, allow_drill)` function! |
| **B4** | Codex | `BLOCKER` | Capital (36c) has only **2** enclosed core cells (`z=-1` is exposed ventral deck per `geometry.rs:206–228`), so 2 Hearts + 1 Nucleus cannot all be enclosed cores; Medium (18c) has all 18 cells exposed, letting players parachute directly onto `SwarmSynapticNucleus`. | **Accepted & Fixed** | Capital enclosed core (`2` cells) = **`1 × SwarmBioPlasmaHeart` + `1 × SwarmSynapticNucleus`**; 2nd `SwarmBioPlasmaHeart` placed in an inner protected non-core cavity behind `SwarmImmuneNode`s. Add **`boarding_entry_mask: u64` (`⊆ exposed_cells_mask`)** on `BoardingGraph`: `VoidOrganism` strictly restricts entry to designated `SwarmChitinWall` cells (`>= 2` hops from `SwarmSynapticNucleus` on Medium, `>= 3` hops on Capital — asserted at generation!). |
| **B5 / PA-B2** | Codex + Party A | `BLOCKER` | `(sample_carrier_cell, polity)` cannot distinguish two friendly slices in one cell; `force_transfer.rs:26–61` merges equal `(source, unit_kind)` slices; `return_detached_slices_safely` can fall back to planets and returns no delivery confirmation. | **Accepted & Fixed** | Add `#[serde(default)] pub carrying_sample: bool` to `GroundUnitSlice`. Canonicalizer NEVER merges `carrying_sample == true` with `false`; during `Extracting`, any slice with `carrying_sample == true` NEVER splits (moves along single shortest path to open breach); if a forced split ever occurs, strictly index `0` inherits `carrying_sample = true`. After `apply_batch_casualties_largest_remainder`, if no surviving slice has `carrying_sample == true`, sample is permanently LOST for the raid. Upgrade `return_detached_slices_safely` to return `ReturnDelivery { to_ship_heads, to_planet_heads, lost_heads, sample_delivered_to_ship }` — reward & `alien_runtime.sample_extracted = true` commit atomically **ONLY** when `sample_delivered_to_ship == true`! |
| **B6** | Codex | `BLOCKER` | `boarding_combat.rs:4847–4909` treated all occupied `exposed_cells_mask` as exits (bypassing `breach_openness_bp`), didn't pathfind to `SwarmChitinWall` when all breaches sealed, and `5890–5969` deleted the campaign on `ExtractingComplete` BEFORE `demo_fuse_days` detonated (plus `Some(2)` took 3 ticks). | **Accepted & Fixed** | Unify `open_exit_mask(camp, graph)` (`breach_openness_bp > 0` for `VoidOrganism`, else `exposed_cells_mask`). When in `Extracting` with `open_exit_mask == 0`, actively pathfind squads to nearest `SwarmChitinWall` cell for 1-day `15%` emergency cut-out (`openness = 4_500`). Replace relative `demo_fuse_days` decrement-on-active-campaign with absolute **`pending_demo_detonation_day: Option<u64>`** + `pending_demo_owner: Option<PolityId>` stored on `ShipDeckRuntimeState` (ticked daily for ships with `Some(...)` so early squad extraction NEVER cancels an armed `NeuralKill` charge!). Define explicit terminal settlement table (§3.4) covering no-friendly-ship, timeout, truce, and external destruction. |
| **B7** | Codex | `BLOCKER` | `BTreeMap<(u8, String), u32>` panics/fails `serde_json::to_string(world)` (`sc-storage/src/v2.rs:232,282,530`) whenever non-empty! Migrating an actively boarded legacy ship mid-campaign breaks cell indices. | **Accepted & Fixed** | Use `#[serde(default, with = "crate::v2::types::map_as_vec")]` for ALL tuple/struct-keyed maps (including `unit_hazard_rem`) and `#[serde(default, with = "crate::v2::types::u8_str_key_map")]` for `BTreeMap<u8, u16>` (`breach_openness_bp`). Perform versioned idempotent load-time migration (`alien_hulls_migration_rev`) that **skips any ship currently in `active_boardings`** until its legacy campaign ends. Add non-empty SQLite/JSON roundtrip test! |
| **B8** | Codex | `BLOCKER` | `ship_intel.rs:39` keys `class_intel` by `(PolityId, BlueprintId)` — disabling write-only still allows reads from old records; hiding only `art_asset` still leaks `alien_kind_label_zh`, `hazard_*`, `blocked_edges`, `phase_edges`, `sample_carrier_cell`; `DesignMultiDeckBlueprint` accepts raw `DeckLayout` so clients could spoof `alien: Some(...)`. | **Accepted & Fixed** | Disable **BOTH read AND write** of `class_intel` for `IronfangScrap` (and `VoidOrganism` individual anomalies). Redact ALL per-cell alien metadata, hazards, `blocked_edges`, `active_rift_fold_edges`, and enemy `sample_carrier_cell` on `fog_unknown` cells in `projection.rs` + `diff_seat_views`. Explicitly reject `layout.alien.is_some()` in `DesignMultiDeckBlueprint` and human refit handlers! Verify with a **two-world byte-identical fog projection & diff test**! |
| **M1** | Codex | `MAJOR` | Draft exposed extra `EnergyPool`/`EngineRoom`/`DelayPinning` plans on `VoidOrganism` and a bogus `VisceralSample -> EnergyPool` fallback on human hulls, conflicting with user Option 2A and scattered `boarding_combat.rs` filters. | **Accepted & Fixed** | `boarding_policy()` strictly locks `VoidOrganism` to **Cruiser & Battleship ONLY** and **ONLY `SabotageSpecial { target: VisceralSample }` + `DestroyShip`** (rejecting `Corvette`, `Destroyer`, `CaptureHull`, `DelayPinning`, and other sabotage targets!). Remove `VisceralSample -> EnergyPool` fallback on human ships — `VisceralSample` is ONLY valid on `VoidOrganism` (and `SilicantForge` `RelicVault`); invalid targets return `Err(CoreError::InvalidCommand)`. Unify all candidate lists, UI buttons, and AI selectors on `boarding_policy().allowed_plans`. |
| **PA-M1** | Party A | `MAJOR` | Friendly coalition fire could blow up a `VoidOrganism` while a `VisceralSample` squad is inside; must not invent a new exploitable suppression bypass. | **Accepted & Fixed** | Reuse existing `boarding_suppression_modifiers` (`boarding_combat.rs:2219`, strict `>= 500` interior heads + `SuppressAndDock` or `>= 15%` seized); extend ONLY for `target == VOID_SWARM_POLITY_ID` so allied (`TradePact`/`MutualDefense`) coalition fleets honor suppression for at most **`6` days** (`suppression_days_used < 6`). Zero parallel suppression rules; 200-man pods cannot trigger it! |
| **M2** | Codex | `MAJOR` | Autopsy numbers drifted (`500/950/4500` vs `550/1050/4600`), Act 3 threshold is actually `8_000` (`void_swarm.rs:1689`, not `7_500`), and multi-polity `2_800` caps could stack too fast via galactic sharing. | **Accepted & Fixed** | Single authoritative table in `combat_intel.rs`: `Cruiser = 550`, `Battleship = 1_050`, per-polity crisis cap = `2_400`, **galactic cumulative bio-excision bonus cap = `3_600`**, Act 1 (`< 4_000`) ceiling = `4_500`, Act 2 (`< 8_000`) ceiling = `8_200`, Act 3 (`>= 8_000`) = `0`. Exact formula: `gain = raw.min(rem_polity).min(rem_act).min(rem_galaxy)` via saturating subtraction, committed in sorted `ShipId` order! |
| **M3** | Codex | `MAJOR` | Ambiguous execution semantics: Silicant multi-furnace ratio vs cliff, Ironfang blocked edge breach vs transit, Rift departure lock vs cell step, `effective_defense()` missing immune & attacker unit context, hazard remainder identity across moves. | **Accepted & Fixed** | Freeze an immutable `DailyAlienBattleSnap` once per campaign tick: `SilicantForge` computes proportional `p = alive_furnaces * 10_000 / total_furnaces`; `IronfangScrap` `blocked_edges` are impassable until `edge_hp == 0` (breached by adjacent attackers; `VoidBreacher`/`SubterraneanSapper` `2×` breach rate), after which edge enters `breached_blocked_edges` as normal corridor; `InversewakeRift` freezes `phase(day)` across the whole tick; pass `DailyAlienBattleSnap` into `effective_defense()` (no ad-hoc overrides); key `unit_hazard_rem` by stable `(PolityId, GroundUnitKind, bool /*carrying_sample*/)` via `map_as_vec` so moving cells preserves exact fractional remainder! |
| **M4 / PA-M2** | Codex + Party A | `MAJOR` | Wild ships had empty `material_bom`; Silicant double-reward risk; Flagship weapon sub-fields & stock cost unspecified; unapproved star-chart/war-score/ecology-drain side effects; silent `CaptureHull` override on wild factions. | **Accepted & Fixed (w/ Scope Trim)** | Register real non-minting salvage `material_bom` on wild ship spawn; single-consumption `alien_runtime.sample_extracted` prevents Silicant `RelicVault` double reward; Flagship deducts `2×` Cruiser `ecological_stock` (`2_200` souls for Starweave) and scales every weapon channel proportionally before recomputing total firepower; **DEFER** unapproved star-chart/war-score/ecology-drain spoils; keep `FactionCombatCapabilities.can_capture_hull` authoritative (`true` for Ironfang/Starweave/Silicant prize capture, `false` for Inversewake & VoidSwarm — zero silent semantic override!). |
| **M5 / PA-M3** | Codex + Party A | `MAJOR` | `417.51s` baseline has only `2.49s` headroom and `P95 = 12.490ms > 12.0ms`; `regional_combat.rs:2411` scans `ship_deck_states` daily and `resolve_ship_boarding_graph` rebuilds graphs per call. | **Accepted & Fixed** | Freeze single authoritative benchmark gate: **`<= 420.0s` AND `P95 <= 12.0ms` on M1 Max `--release`** (explicitly documenting `7e85b01` baseline `417.51s / 12.490ms`). Phase 0 instruments micro-phase timings in `two_century_7civ_swarm_bench`, eliminates the measured #1 daily P95 hotspot (plus avoids repeated `build_boarding_graph_from_deck_layout` calls per campaign tick by computing `graph` ONCE per active campaign tick!), and proves `<= 420.0s & P95 <= 12.0ms` on real 100-year runs! |
| **m1 / PA-m1** | Codex + Party A | `MINOR` | Defense count said 8 but listed 9; existing `void_swarm.rs:2288` immunity unit test asserts Swarm unboardable. | **Accepted & Fixed** | Explicitly lock **`9` new `InternalDefenseKind` variants** with exhaustive display-name & projection test; update `void_swarm.rs:2288` test to verify `Corvette` unboardable, `CaptureHull` forbidden on all Swarm hulls, and `VisceralSample`/`DestroyShip` allowed on `Cruiser`/`Battleship`. |
| **m2** | Codex | `MINOR` | `SwarmSynapticNucleus` shared artwork with `SwarmBioPlasmaHeart` (mission target ambiguity). | **Accepted & Fixed** | Split into dedicated **`tile_swarm_bio_heart.webp`** AND **`tile_swarm_synaptic_nucleus.webp`** (**26 `.webp` assets total**: 5 hull backdrops + 21 compartment/organ tiles), each with a complete explicit `AlienCellKind -> asset_path` mapping table! |
| **m3** | Codex | `MINOR` | `rift_phase_days_left` and fog-filtered `visible_blocked_edges` not projected in Rust/CLI. | **Accepted & Fixed** | Compute & project `rift_phase_index`, `rift_phase_days_left`, `visible_blocked_edges`, and `visible_rift_fold_edges` strictly in Rust `SeatView` + `sc-cli render.rs` (zero JS countdown/graph math!). |

### Preserved Minority Dissent & Scope Trim Decisions
- **Codex Trim Adopted (Clean MVP Focus)**:
  - Deferred non-Swarm mid-battle spawners (`FungalBilge` continuous spawn, `BoneAltar` echo spawn, `VacuumServoFoundry` repair queue, `SoulChoirSanctum` mid-battle recall) and unapproved side-effect spoils (star-chart discovery, ecology drain, war-score bonus). **Why**: Reserving live dynamic organism spawning exclusively for **Void Bio-Swarm's living immune system** makes the Swarm bio-leviathan feel radically distinct from the 4 Wild Factions while cutting 4 complex state-surface loops!
- **Party A Retention Over Codex Deferral (User Requirement Grounding)**:
  - **Retained 2 Living Immune Unit Species** (`SwarmPhagocyteSwarm` 溶蚀白胞虫群 + `SwarmAntibodyStalker` 骨刃抗体猎手, `is_non_human = true`, zero human recruitment/economy hooks). **Why**: The user explicitly requested *"虫群的大型巨型舰本身就是一只巨大虫，里面设计应该是类似虫子的内脏和免疫系统之类的，你设计设计，要有一些差异性和新鲜感"*. Having early white-cell phagocytes escalate into late-stage bone-blade antibody hunters racing along `SwarmVascularArtery` delivers unmistakable biological-immune drama at minimal code cost (~30 lines in `GroundUnitKind`).

---

## 2. Authoritative Data Model & Serde Contracts

All new fields carry `#[serde(default)]` for seamless backward compatibility with pre-existing SQLite saves. Every tuple/struct-keyed map uses `crate::v2::types::map_as_vec`; every `u8`-keyed map uses `crate::v2::types::u8_str_key_map`.

### 2.1 `crates/sc-core/src/v2/ship/layout.rs`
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
    // IronfangScrap (5)
    IronfangShantyWarren,
    IronfangJunkBarricade,
    IronfangSlagBoiler,
    IronfangFungalBilge,
    IronfangWarbossThrone,
    // StarweaveCrystal (5)
    StarweaveCrystalGallery,
    StarweaveResonancePrism,
    StarweaveSoulSanctum,
    StarweaveSailHeart,
    StarweaveSpireBridge,
    // SilicantForge (5)
    SilicantVacuumFoundry,
    SilicantInductionFurnace,
    SilicantCoolantConduit,
    SilicantRelicVault,
    SilicantCogNexus,
    // InversewakeRift (5)
    InversewakeEntropyHall,
    InversewakePhaseGate,
    InversewakeBoneAltar,
    InversewakeRiftWell,
    InversewakeWhisperHelm,
    // VoidOrganism (7)
    SwarmChitinWall,
    SwarmVascularArtery,
    SwarmDigestiveCavity,
    SwarmAcidSac,
    SwarmImmuneNode,
    SwarmBioPlasmaHeart,
    SwarmSynapticNucleus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PhaseEdge {
    pub a: CellId,
    pub b: CellId,
    /// Active when `((day + phase_offset as u64) / 3) % 3 == open_phase as u64`.
    pub open_phase: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlienLayout {
    pub style: HullArchitectureStyle,
    #[serde(default = "default_alien_gen_rev")]
    pub generator_rev: u16,
    /// Exact length = `chassis.cell_count()` (`6 / 18 / 36 / 60`), indexed by `CellId as usize`.
    pub cells: Vec<AlienCellKind>,
    /// Canonical undirected `(min(a,b), max(a,b))` base infantry-passable corridors (contains spanning tree `T` + style edges).
    /// Provably connected without vertical drill!
    #[serde(default)]
    pub base_edges: Vec<(CellId, CellId)>,
    /// Canonical undirected `(min(a,b), max(a,b))` destructible scrap barricades (strictly disjoint from spanning tree `T`).
    #[serde(default)]
    pub blocked_edges: Vec<(CellId, CellId)>,
    /// Additive 3-phase Rift fold edges layered strictly ON TOP of `base_edges`.
    #[serde(default)]
    pub phase_edges: Vec<PhaseEdge>,
    /// Deterministic phase offset `0..=2`.
    #[serde(default)]
    pub phase_offset: u8,
    /// Bitmask of valid exterior boarding entry cells (`⊆ exposed_cells_mask`).
    /// For `VoidOrganism`, strictly designated `SwarmChitinWall` cells (`>=2` hops from Nucleus on Medium, `>=3` on Capital).
    #[serde(default)]
    pub boarding_entry_mask: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlienRuntime {
    /// True once this hull's lifetime `VisceralSample` / `RelicVault` extraction has been claimed (anti-replay!).
    #[serde(default)]
    pub sample_extracted: bool,
    /// Finite remaining living immune organism reserve (VoidOrganism ONLY: Medium=3_600, Capital=7_200).
    #[serde(default)]
    pub internal_reserve_heads: i64,
    /// Single authoritative remaining Starweave soul balance for this ship (`500/800/1_100/2_200` initial).
    #[serde(default)]
    pub starweave_soul_quota: i64,
    /// `IronfangSlagBoiler` cells that have already triggered their one-shot explosion.
    #[serde(default)]
    pub detonated_boilers: Vec<CellId>,
    /// Armed `DestroyShip` / `NeuralKill` detonation day persisted on the ship so early squad extraction NEVER cancels detonation!
    #[serde(default)]
    pub pending_demo_detonation_day: Option<u64>,
    #[serde(default)]
    pub pending_demo_owner: Option<PolityId>,
    /// Pre-registered non-minting salvage stock recorded at wild ship spawn.
    #[serde(default, with = "crate::v2::types::map_as_vec")]
    pub registered_salvage_bom: BTreeMap<GoodId, i64>,
}
```
- `DeckLayout` adds `#[serde(default)] pub alien: Option<AlienLayout>`.
- `ShipDeckRuntimeState` adds `#[serde(default)] pub alien_runtime: Option<AlienRuntime>`.
- Human design & refit handlers (`DesignMultiDeckBlueprint`, `StartDeckInteriorRefit`) strictly reject `layout.alien.is_some()` with `CoreError::InvalidCommand`.

### 2.2 `crates/sc-core/src/v2/ship/boarding_graph.rs`
- Add **9** `InternalDefenseKind` variants (with exhaustive name/label/projection unit test):
  1. `ScrapJunkBarricade`（废料焊墙）
  2. `JuryRiggedFlakNest`（不吃电铆钉土炮巢）
  3. `HardlightPrismWall`（硬光折光壁）
  4. `HarmonicDisruptorNode`（谐波震荡晶塔）
  5. `MagneticForgeSeal`（电磁铸铁闸）
  6. `RailServoSentry`（导轨机仆哨戒）
  7. `WailingBoneWard`（哀嚎骨刺结界）
  8. `MuscularSphincterValve`（肌肉括约肌瓣膜）
  9. `AcidSporePolyp`（喷酸息肉囊）
- Add to `BoardingGraph`:
  - `pub architecture_style: HullArchitectureStyle`
  - `pub alien_cells: Vec<AlienCellKind>` (empty for `ImperialModular`)
  - `pub boarding_entry_mask: u64` (`== exposed_cells_mask` for `ImperialModular` / Wild Factions; designated `SwarmChitinWall` cells for `VoidOrganism`)
  - `pub blocked_edges: Vec<(u8, u8)>` (sorted canonical)
  - `pub phase_edges: Vec<PhaseEdge>`
  - `pub phase_offset: u8`
  - Semantic bitmasks: `warboss_throne_mask`, `slag_boiler_mask`, `resonance_prism_mask`, `induction_furnace_mask`, `relic_vault_mask`, `swarm_chitin_mask`, `swarm_artery_mask`, `swarm_immune_mask`, `swarm_heart_mask`, `swarm_nucleus_mask`
- **Single Unified Edge Query (B3 Closure)**:
  ```rust
  pub fn active_neighbors(
      &self,
      cell: u8,
      rift_phase: u8,
      breached_blocked_edges: &[(u8, u8)],
      allow_vertical_drill: bool,
  ) -> u64
  ```
  - For `ImperialModular`: identical to existing `same_deck_adj | shaft_adj | (if allow_vertical_drill { drill_adj } else { 0 })`.
  - For Alien hulls: uses persisted `base_edges` + any `blocked_edges` already in `breached_blocked_edges` + any `phase_edges` where `open_phase == rift_phase` + optional drill edges (NEVER auto-restoring unselected grid edges!).
  - **100% of boarding BFS / movement / extraction / visibility / defense queries call `graph.active_neighbors(...)`**!

### 2.3 `crates/sc-core/src/v2/ground_warfare.rs` & `boarding_combat.rs`
- `GroundUnitKind`: add 2 non-human Swarm immune variants (`is_non_human = true`, unrecruitable, zero human population / training / economy touch):
  - `SwarmPhagocyteSwarm`（溶蚀白胞虫群）
  - `SwarmAntibodyStalker`（骨刃抗体猎手）
- `GroundUnitSlice`: add `#[serde(default)] pub carrying_sample: bool` (never merged with `false` in `force_transfer::canonicalize_slices`; deterministic first-slot inheritance if ever forced to split; non-splitting during `Extracting`!).
- `SabotageTarget`: add `VisceralSample`（活体器官采样 / 圣柜窃取）.
- `ShipBoardingCampaign`: add (all `#[serde(default)]`):
  - `#[serde(default, with = "crate::v2::types::u8_str_key_map")] pub breach_openness_bp: BTreeMap<u8, u16>`
  - `#[serde(default, with = "crate::v2::types::map_as_vec")] pub blocked_edge_hp_bp: BTreeMap<(u8, u8), u16>`
  - `#[serde(default)] pub breached_blocked_edges: Vec<(u8, u8)>`
  - `#[serde(default)] pub immune_escalation_bp: u16`
  - `#[serde(default)] pub current_rift_phase: u8`
  - `#[serde(default, with = "crate::v2::types::map_as_vec")] pub unit_hazard_rem: BTreeMap<(PolityId, GroundUnitKind, bool), u32>`
- `EnemyCombatIntel` (`combat_intel.rs`): add `#[serde(default)] pub bio_excision_bonus_bp: u32`; `VoidSwarmBook` adds `#[serde(default)] pub galaxy_bio_excision_bonus_bp: u32` & `#[serde(default)] pub bio_excision_samples_extracted: u32`.

---

## 3. Five-Faction Asymmetric Signatures, Single-Truth Invariants & Terminal Settlement Table

### 3.1 Single Authoritative Permission Gate (`boarding_policy`)
Every command (`launch_boarding_assault_with_plan`, `set_boarding_mission_plan`, `dispatch_boarding_wave`), UI candidate list, and AI planner queries ONE function:

| Hull Style | Eligible Chassis | Allowed Mission Plans | `can_capture_hull` | `class_intel` Sharing |
|---|---|---|---|---|
| `ImperialModular` | All warships | `CaptureHull`, `DestroyShip`, `SabotageSpecial(Engine/Energy/Ordnance/Citadel)`, `DelayPinning` | `true` | Enabled (`BlueprintId`) |
| `IronfangScrap` | Corvette / Cruiser / Battleship | `CaptureHull`, `DestroyShip`, `SabotageSpecial(Engine/Energy/Ordnance/Citadel)`, `DelayPinning` | `true` (prize capture) | **DISABLED (read & write)** |
| `StarweaveCrystal` | Corvette / Cruiser / Battleship | `CaptureHull`, `DestroyShip`, `SabotageSpecial(Engine/Energy/Ordnance/Citadel)`, `DelayPinning` | `true` (prize; souls -> `lost`) | Enabled |
| `SilicantForge` | Corvette / Cruiser / Battleship | `CaptureHull`, `DestroyShip`, `SabotageSpecial(VisceralSample/Engine/Energy/Citadel)`, `DelayPinning` | `true` (prize capture) | Enabled |
| `InversewakeRift` | Corvette / Cruiser / Battleship | `DestroyShip`, `SabotageSpecial(Engine/Energy/Citadel)`, `DelayPinning` | **`false`** | Enabled |
| `VoidOrganism` | **`Cruiser` (18c) & `Battleship` (36c) ONLY** | **`SabotageSpecial(VisceralSample)` & `DestroyShip` (`NeuralKill`) ONLY** | **`false`** | **DISABLED (read & write)** |

*(Human hulls strictly reject `SabotageSpecial(VisceralSample)` — zero silent fallback to `EnergyPool`!)*

### 3.2 Daily Immutable Snapshot (`DailyAlienBattleSnap`) & Per-Faction Pure-Integer Mechanics

At the start of each active campaign day, build ONE immutable `DailyAlienBattleSnap` (`style`, `rift_phase`, `rift_phase_days_left`, `silicant_power_ratio_bp`, `immune_escalation_bp`, `alive_prism_mask`, `alive_immune_node_count`):

1. **`IronfangScrap`（铁牙废土拼焊窝棚）**:
   - **Topology**: Deterministic per-ship spanning tree `T` (`base_edges`) + `35%` extra edges (`25%` of extra edges become destructible `blocked_edges` starting at `edge_hp = 10_000 bp`; NEVER part of `T`). Adjacent attackers breach `blocked_edges` (`2_500 bp/day` base, `5_000 bp/day` with `VoidBreacher`/`SubterraneanSapper`); once `0`, edge joins `breached_blocked_edges`.
   - **Defenses**: `JuryRiggedFlakNest` (`def +1_600 bp`, `ap +1_800 bp`, **ignores `!is_powered`**; `SubterraneanSapper` halves bonus & deals `2×` turret wear).
   - **Explosive `IronfangSlagBoiler`**: One-shot detonation when `cell_hp_bp <= 3_000` (or first sabotage hit) and `!detonated_boilers.contains(&c)`: inflicts `1_600 bp` casualties in cell & `500 bp` in `active_neighbors` (`ExoHazmatRanger` halved, via `apply_batch_casualties_largest_remainder`), marks cell detonated.
   - **Decapitation Rout**: Holding `IronfangWarbossThrone` uncontested for **`1` day** wins immediately!

2. **`StarweaveCrystal`（织星晶骨曲廊古舟）**:
   - **Resonance Network**: For each cell, let `k = count of intact unseized StarweaveResonancePrism cells within 2 crystal hops` (`0..=3`):
     - `defender_mult_bp = 10_000 + 1_600 * k`
     - `advance_rate_bp = 10_000 - 800 * k`
     - `SubterraneanSapper` & `VoidBreacher` deal `2×` progress/wear against `ResonancePrism`; cutting `StarweaveSailHeart` disables `HardlightPrismWall` & `HarmonicDisruptorNode`.
   - **Single-Source `18,000` Soul Proof**:
     - Spawn costs unchanged: `Corvette=500, Destroyer=800, Cruiser=1_100, Battleship=2_200` (`free -= S`, `committed += S`, `alien_runtime.starweave_soul_quota = S`).
     - Ship initial boarding garrison capped at `<= starweave_soul_quota`.
     - Boarding defender casualty `d`: `loss = d.min(quota)`; `quota -= loss`; `reconcile_starweave_souls` reads `alien_runtime.starweave_soul_quota` directly, moving `loss` from `committed -> lost` once.
     - Ship destruction OR capture by another polity: `finalize_ship_removal` / capture zeroes `quota = 0`, shifting remaining souls `committed -> lost` once.
     - `execute_starweave_withdrawal`: ships remain alive under Starweave, so `quota` is NOT refunded! Only actual ship decommission returns remaining `quota` to `free`.
     - Invariant `free + committed + lost == 18_000` holds identically on every tick!

3. **`SilicantForge`（硅枢无氧熔炉圣殿）**:
   - **Proportional Furnace Power `p`**: `p = (intact_unseized_furnaces * 10_000) / total_furnaces.max(1)` (`0` if `weapon_gear == Offline0`).
   - **Defense**: `MagneticForgeSeal` + `RailServoSentry` scale smoothly: `defender_mult_bp = 10_000 + (4_200 * p) / 10_000`.
   - **Permanent Vacuum + Thermal Hazard**: `hazard_loss_bp = 200 + (650 * p) / 10_000` (`ExoHazmatRanger` `1/4×`, `GenePaladin` `1/3×`, Silicant units immune).
   - **`RelicVault` Heist**: `SabotageSpecial(VisceralSample)` targets `SilicantRelicVault` (2d decode -> safe ship extraction -> awards registered relic salvage once via `sample_extracted = true`).

4. **`InversewakeRift`（裂隙亚空间畸变回廊）**:
   - **Predictable 3-Phase Corridors**: `phase = ((day + phase_offset) / 3) % 3`, `days_left = 3 - ((day + phase_offset) % 3)`, frozen across the entire tick. Active edges = `base_edges ∪ {e ∈ phase_edges | e.open_phase == phase}` (`14_500 bp` shortcut advance vs `7_500 bp` base corridor).
   - **Entropy Hazard & Paladin Counter**: `hazard_loss_bp = 650` + `-2_000 bp` morale; `GenePaladin` cuts hazard in its cell to `200 bp` and nullifies morale debuff.
   - **Non-Capturable**: `can_capture_hull = false` (`DestroyShip` / `SabotageSpecial` / `DelayPinning` only).

5. **`VoidOrganism`（噬星虫潮活体生物巨兽 — 选项 2A）**:
   - **Anatomy (`Cruiser` 18c / `Battleship` 36c ONLY)**:
     - **Medium (18c, 2 decks)**: outer `SwarmChitinWall` (`boarding_entry_mask`, `>= 2` hops from Nucleus), `SwarmVascularArtery`, `SwarmDigestiveCavity`/`SwarmAcidSac`, `2 × SwarmImmuneNode`, `1 × SwarmBioPlasmaHeart`, `1 × SwarmSynapticNucleus`.
     - **Capital (36c, 3 decks)**: outer `SwarmChitinWall` (`boarding_entry_mask`, `>= 3` hops from Nucleus), vertical `SwarmVascularArtery` (`13_500 bp`), `SwarmDigestiveCavity`/`SwarmAcidSac`, `4 × SwarmImmuneNode`, `1` inner non-core `SwarmBioPlasmaHeart`, and **enclosed core (`2` cells) = `1 × SwarmBioPlasmaHeart` + `1 × SwarmSynapticNucleus`**!
   - **Immune Escalation & Finite Reserve (`Medium: 3_600, Capital: 7_200`)**:
     - `immune_bp = min(10_000, 350 * days_elapsed + 900 * damaged_or_seized_organs)`
     - `acid_bp = 500 + (1_100 * immune_bp) / 10_000` (`ExoHazmatRanger` `1/4×`, `GenePaladin` `1/3×`, Swarm immune units immune)
     - `heal_bp = 900 + (900 * immune_bp) / 10_000`
     - Every 2 days, intact unseized `SwarmImmuneNode`s draw from `internal_reserve_heads`:
       - `immune_bp < 4_000`: spawn up to `450` `SwarmPhagocyteSwarm`
       - `immune_bp >= 4_000`: spawn up to `220` `SwarmAntibodyStalker` + `250` `SwarmPhagocyteSwarm`
   - **Progressive Breach Healing & Unified Exits**:
     - Breach entry cells start at `breach_openness_bp[c] = 10_000`. Daily drain = `if attacker_in_cell { heal_bp / 2 } else { heal_bp }`.
     - `open_exit_mask = { c | breach_openness_bp[c] > 0 }`. When `Extracting` and `open_exit_mask == 0`, squads pathfind to nearest `SwarmChitinWall` cell and execute a 1-day `15%` emergency cut-out reopening `openness = 4_500`.
   - **Mission 1 — `VisceralSample`**:
     - Hold intact `SwarmBioPlasmaHeart` or `SwarmImmuneNode` uncontested for `2` days -> marks ONE surviving attacker slice `carrying_sample = true` & switches to `Extracting` (sample slice NEVER splits).
     - On `return_detached_slices_safely` returning `sample_delivered_to_ship == true` (and `!alien_runtime.sample_extracted`):
       - Atomically sets `alien_runtime.sample_extracted = true`;
       - Commits `combat_intel::record_bio_excision_sample(world, polity_id, hull_class)` in sorted `ShipId` order:
         - `raw = Cruiser ? 550 : 1_050`
         - `rem_polity = 2_400u32.saturating_sub(polity_bio_bonus)`
         - `rem_galaxy = 3_600u32.saturating_sub(galaxy_bio_bonus)`
         - `rem_act = if eff < 4_000 { 4_500 - eff } else if eff < 8_000 { 8_200 - eff } else { 0 }`
         - `gain = raw.min(rem_polity).min(rem_galaxy).min(rem_act)`
   - **Mission 2 — `NeuralKill` (`DestroyShip`)**:
     - On Medium (18c), requires `>= 1` `SwarmImmuneNode` seized/destroyed before arming charge on `SwarmSynapticNucleus`.
     - Hold `SwarmSynapticNucleus` uncontested for `2` days -> writes `alien_runtime.pending_demo_detonation_day = Some(world.clock.day + 2)` + `pending_demo_owner = Some(attacker_polity)` and enters `Extracting`.
     - Even if the squad extracts cleanly on day `+1` and closes the campaign, the daily armed-detonation ticker detonates the charge on `world.clock.day >= detonation_day` and destroys the Bio-Leviathan cleanly via `finalize_ship_removal`!
   - **Friendly Suppression (Reuse Existing Rule)**:
     - Reuse `boarding_suppression_modifiers` (`>= 500` interior heads + `SuppressAndDock` or `>= 15%` seized), allowing allied coalition fleets (`TradePact`/`MutualDefense`) to honor suppression for up to **`6` days** against `VoidOrganism`!

### 3.3 Wild Faction Capital Flagships (`wild_factions.rs`)
- Extend `spawn_wild_fleet(world, kind, sys_id, corvettes, cruisers, battleships)`.
- When a Wild Faction enters `ActiveInvasion` with `0` living Battleships and `ecological_stock >= 2 * cruiser_cost` (respecting exact `2_200` soul cost for Starweave and crisis slot caps), spawn **1** 3-deck 36-cell Flagship with every weapon channel (`kinetic`, `thermal`, `missile`, `pd`) scaled cleanly `185%` from Cruiser before recomputing total firepower, and pre-registered non-minting `registered_salvage_bom`.

### 3.4 Explicit Terminal Settlement Table (`VoidOrganism` & Alien Boarding)
| Terminal Event | Surviving Interior Attackers | `carrying_sample` Slice | In-Transit Waves | Target Hull |
|---|---|---|---|---|
| **Sample Extracted to Friendly Ship** | Returned via `return_detached_slices_safely` | `sample_delivered_to_ship == true` -> commit autopsy + `sample_extracted = true` | Recalled safely | Remains alive (battle continues) |
| **No Friendly Ship in System during Extraction** | Stranded -> combat/acid attrition until relief arrives or `0` | Lost if slice reaches `0` (planet fallback does NOT grant sample!) | Recalled safely | Remains alive |
| **Campaign Timeout / Truce / Stalemate** | Returned via `return_detached_slices_safely` (if friendly ship present, else lost cleanly via `apply_losses_to_detached_slices`) | Lost on truce/timeout unless explicitly extracted to ship | Recalled safely | Remains alive |
| **External Gunfire Destroys Hull Mid-Boarding** | Settled via `finalize_ship_removal` (`0` person drift!) | Permanently lost | Recalled safely | Deleted cleanly via `finalize_ship_removal` |
| **Armed `NeuralKill` Detonates (`day >= pending_demo_detonation_day`)** | Any still-aboard attackers settled via `finalize_ship_removal`; already-extracted squads already safe! | N/A | Recalled safely | Deleted cleanly via `finalize_ship_removal` |

---

## 4. Visual-First Offline `.webp` Art Pack (26 Original Assets) & Zero-Leak Fog UI

### 4.1 Complete 26-Asset Manifest (`web/assets/ship_designer/alien/`)
Strict top-down orthographic blueprint style, unified upper-left cold-rim lighting, **ZERO baked text**, **subdued center luminance** so red/blue troop dots & elite icons pop cleanly, `<= 45 KB` per `.webp`:
- **5 Hull Backdrops (`1024×1024` `.webp`)**:
  - `bg_ironfang_hulk.webp`, `bg_starweave_ark.webp`, `bg_silicant_forge.webp`, `bg_inversewake_rift.webp`, `bg_voidswarm_bio.webp`
- **21 Distinct Compartment / Organ Tiles (`512×512` `.webp`, explicit 100% `AlienCellKind` coverage)**:
  - **Ironfang (4)**: `tile_ironfang_shanty.webp` (`ShantyWarren`), `tile_ironfang_barricade.webp` (`JunkBarricade`), `tile_ironfang_boiler.webp` (`SlagBoiler`), `tile_ironfang_throne.webp` (`WarbossThrone`, `FungalBilge` + distinct SVG badge)
  - **Starweave (4)**: `tile_starweave_gallery.webp` (`CrystalGallery`), `tile_starweave_prism.webp` (`ResonancePrism`), `tile_starweave_sanctum.webp` (`SoulSanctum`, `SailHeart` + SVG icon), `tile_starweave_spire.webp` (`SpireBridge`)
  - **Silicant (4)**: `tile_silicant_foundry.webp` (`VacuumFoundry`, `CoolantConduit` + SVG badge), `tile_silicant_furnace.webp` (`InductionFurnace`), `tile_silicant_vault.webp` (`RelicVault`), `tile_silicant_nexus.webp` (`CogNexus`)
  - **Inversewake (4)**: `tile_inversewake_hall.webp` (`EntropyHall`, `RiftWell`), `tile_inversewake_gate.webp` (`PhaseGate`), `tile_inversewake_altar.webp` (`BoneAltar`), `tile_inversewake_helm.webp` (`WhisperHelm`)
  - **VoidSwarm (5 — distinct Heart vs Synaptic Nucleus!)**: `tile_swarm_chitin.webp` (`ChitinWall`, `VascularArtery` + vascular SVG overlay), `tile_swarm_stomach.webp` (`DigestiveCavity`, `AcidSac`), `tile_swarm_immune_node.webp` (`ImmuneNode`), `tile_swarm_bio_heart.webp` (`BioPlasmaHeart`), `tile_swarm_synaptic_nucleus.webp` (`SynapticNucleus`)

### 4.2 Zero-Leak Observer Projection (`projection.rs` + `render.rs` + `ship_deck_svg.js` + `ship_cutaway_tabs_ui.js`)
- **`ViewCutawayCell`**: When `intel_state == "fog_unknown"`:
  - `art_asset = None`, `alien_kind_label_zh = None`, `hazard_label_zh = None`, `hazard_loss_bp = 0`!
- **`ViewBoardingCampaign`**:
  - Adds `architecture_style`, `style_label_zh`, `deck_layer_labels_zh`, `allowed_plans`, `can_capture_hull`, `immune_escalation_pct`, `breach_openness_pct_by_cell` (only known/entry cells), `rift_phase_index`, `rift_phase_days_left`, `visible_blocked_edges` & `visible_rift_fold_edges` (strictly filtered so BOTH endpoints are known to viewer!), `sample_carrier_cell` (strictly `None` unless viewer is attacker/owner!), `sample_extracted`, `pending_demo_detonation_day`.
- **Two-World Fog Invariant Test**: Construct two worlds differing ONLY in hidden alien cells/seeds behind `fog_unknown`; assert `serde_json::to_string(&view_a) == serde_json::to_string(&view_b)` byte-for-byte!
- **Co-Evolution Parity**: Every new field is rendered in BOTH `crates/sc-cli/src/render.rs` (headless parity) and `web/js/ship_deck_svg.js` / `web/js/ship_cutaway_tabs_ui.js` via `morphHtml` + `decoding="sync"` (zero JS gameplay math!).

---

## 5. Phased Implementation Plan & Quantified Acceptance Gates

### Execution Sequence (Strictly Incremental, Verified at Every Phase)
1. **Phase 0 — Micro-Phase Perf Profiling & P95 Hotspot Elimination**:
   - Instrument `two_century_7civ_swarm_bench` with per-subsystem daily micro-phase timing (`military`, `regional_combat`, `boarding`, `ground`, `wild_factions`, `ai_daily`, `economy`).
   - Identify and optimize the measured #1 daily P95 hotspot (plus cache `BoardingGraph` once per campaign tick instead of rebuilding per helper call) so baseline drops safely under `<= 405s` and `P95 <= 11.5ms` BEFORE adding alien boarding work!
2. **Phase 1 — Data Model, Persistence, Conservation & Space-Combat Isolation**:
   - Implement `HullArchitectureStyle`, `AlienCellKind`, `AlienLayout`, `AlienRuntime`, `boarding_entry_mask`, `base_edges`, `carrying_sample`, `pending_demo_detonation_day`, `map_as_vec`/`u8_str_key_map` serde, versioned load-time migration (skipping active legacy boardings), `regional_combat.rs:1383` `alien.is_none()` guard, `finalize_ship_removal` single deletion path, `reconcile_starweave_souls` single-source quota, and `DesignMultiDeckBlueprint` anti-spoof guard.
3. **Phase 2 — `alien_hulls.rs` Generator + Unified `active_neighbors` + 5-Faction & VoidSwarm Boarding Loop + AI Swarm `VisceralSample` Planner**:
   - Implement deterministic spanning-tree generator for all 5 architectures (with connectivity & minimum-hop assertions), `boarding_policy()`, `DailyAlienBattleSnap`, Ironfang/Starweave/Silicant/Inversewake/VoidOrganism rules, 2 Swarm immune organisms, progressive breach healing + emergency cut-out, physical `carrying_sample` extraction + Act/polity/galaxy-capped `record_bio_excision_sample`, Wild Faction Capital Flagships, and tactical human AI selection of `VisceralSample` (during Act 1–2 with `ExoHazmatRanger`/`GenePaladin` squads!) & `DestroyShip` on Swarm Cruiser/Battleships.
4. **Phase 3 — Offline 26-Asset `.webp` Generation (Parallel `image-generator` Subagents) + Co-Evolved `SeatView` / `sc-cli` / SVG UI**:
   - Generate all 26 bespoke `.webp` assets in `web/assets/ship_designer/alien/`, visually verify via `read_file`, wire fog-masked projection in `projection.rs`, `render.rs`, `ship_deck_svg.js`, and `ship_cutaway_tabs_ui.js`.
5. **Phase 4 — Full Verification Gate, 100-Year Paired Bench, Live `ego-browser` QA & Dual-Repo Push**:
   - Run all acceptance gates below; update `README.md` & `docs/MASTER_ARCHITECTURE_AND_AGENT_GUIDE.md`; commit & push to `Leehow/starcompany:main` and `Littleyd/stellaris-headless:starcompany`.

### Quantified Acceptance Gates (All Must Pass)
1. **Static & Determinism Gate**: `0` `HashMap`/`HashSet`, `0` floats in sim logic, `0` compiler warnings, `node --check` passes on all 24 JS modules, 1-thread vs multi-thread bit-exact world hash match (`BIT_EXACT_DETERMINISM_OK`).
2. **Unit & Contract Suite (`303+` existing + `>= 12` new targeted tests)**:
   - All 5 styles × all eligible chassis × multiple seeds × all 3 Rift phases: provable non-drill connectivity + `boarding_entry_mask` minimum-hop assertions;
   - Starweave multi-event ledger (`spawn -> board casualties -> withdrawal (no refund!) -> capture/destroy -> decommission`) proving `free + committed + lost == 18_000` at every step;
   - Space gunfire equivalence test comparing wild/swarm ship damage before & after attaching `AlienLayout`;
   - VoidSwarm full loop (`VisceralSample` survive & extract -> single-use `sample_extracted`, carrier death loses sample, planet fallback denies reward, breach healing + 1-day cut-out, early extraction + persisted `pending_demo_detonation_day` `NeuralKill`);
   - Two-world byte-identical fog-of-war `SeatView` & `diff_seat_views` test;
   - Non-empty SQLite/JSON roundtrip test (with non-empty `unit_hazard_rem`, `breach_openness_bp`, `carrying_sample`, `pending_demo_detonation_day`);
   - `DesignMultiDeckBlueprint` rejects `alien.is_some()`.
3. **100-Year (36,000-Day) 7-Civ + 4 Wild Factions + Void Swarm Bench (M1 Max `--release`)**:
   - Total runtime **`<= 420.0s`** AND **`P95 <= 12.0ms`**;
   - **`0 mCr`** ledger drift, **`0 persons`** population drift, **`0`** Starweave soul conservation drift;
   - All 4 Wild Factions active (with Flagships spawned on `ActiveInvasion`), Void Swarm sweeps & reaches `Purged`, AND real AI bio-excision telemetry printed (`eligible_swarm_targets > 0`, `swarm_boarding_launches > 0`, `bio_samples_extracted > 0`, Act 1/2/3 dates logged!).
4. **Live End-to-End Dual-Transport QA (`sc-server` + `sc-cli` + `ego-browser`)**:
   - Verify `sc-cli schema`, `sc-cli state`, `sc-cli cmd` on alien/swarm boarding + live WebSocket sync & visual inspection of bespoke `.webp` alien cutaway decks in `ego-browser`.
