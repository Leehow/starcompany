# Final Hardened Design (`06_final_design.md`): Mandatory Ground Conquest, 3D Multi-Deck Boarding Warfare with Live External Reinforcements & Four-Faction Asymmetric Wild Invasions

> **Status**: Hardened Final Specification ready for user sign-off before implementation.
> **Grounded Commit**: `fdad1ae5c3b85bfa95babb59e2677a47cc5f3818`
> **Tri-Party Provenance**: Synthesized from blind Stage 1 drafts ([01_draft_party_a.md](01_draft_party_a.md), [01_draft_codex.md](01_draft_codex.md)), merged in [04_merged_design_v1.md](04_merged_design_v1.md), and stress-tested by Stage 5 blind adversarial red-team reviews ([05_review_party_a.md](05_review_party_a.md) + [05_review_codex.md](05_review_codex.md), `gpt-6.3-astra`, `effort=high`). **100% of all `BLOCKER` and `MAJOR` findings are closed below.**

---

## 1. Review Closure Matrix (100% Closure of All Party A & Codex Findings)

| Review ID | Severity | Defect Summary | Resolution Status & Concrete Architectural Fix |
|---|---|---|---|
| **Codex B1 + Party A-B1** | `BLOCKER` | `ForceLot` mirror table creates dual-source-of-truth desync with `PlanetPopPool.ground_garrison_persons`, `assigned_ship_persons`, `ship_cohorts`, `ship_ground_slices`, and `ship_deck_states.cell_cohorts` | **Accepted & Fixed (§3.2)**: **Delete mirror `ForceLot` table completely.** Keep `PlanetPopPool` + `ship_cohorts` + `ship_ground_slices` + `cell_cohorts` + `planet_forces` as the SINGLE persistent source of truth for seated troops. `force_transfer.rs` is a pure atomic two-phase transaction module (`reserve -> commit/rollback` exactly once); ONLY actively detached slices live on `ShipBoardingCampaign` (`pending_waves`, `attacker_by_cell`) and `PlanetaryInvasionCampaign` (`attacker_slices`). `reconcile_or_migrate_ship_cohorts` and `verify_ship_cohort_conservation` sum the complete exhaustive bucket enum so active detached troops are never overwritten or misclassified as orphans. |
| **Codex B2** | `BLOCKER` | Existing `ground_warfare.rs:2175-2196, 2264` re-aggregates live fleet troops daily instead of detaching them, allowing 1 fleet to invade 2 planets simultaneously with identical troops | **Accepted & Fixed (§3.3)**: `LaunchPlanetaryInvasion` atomically detaches specified `attacker_slices: Vec<GroundUnitSlice>` from fleet ships into `PlanetaryInvasionCampaign` (transferring `assigned_ship_persons -> ground_garrison_persons` atomically). Daily surface combat reads ONLY `camp.attacker_slices`; fleets in orbit supply orbital support/evacuation/reinforcement. Single unified exit `conclude_ground_campaign()` handles Victory / Defeat / Evacuation / Ceasefire / 180d Timeout. |
| **Codex B3 + Party A-B3** | `BLOCKER` | `ground_warfare.rs:2005-2018` blocks attacking own planet (making wild-occupied colonies un-liberatable); partial multi-planet peace leaves stale `surface_controller`; `VoidSwarm` devouring/liberation broken by mandatory ground rule | **Accepted & Fixed (§3.3)**: Define 3 orthogonal relations: `legal_owner` (`pl.owner_polity`), `surface_controller` (`pf.surface_controller`, unifying BOTH human enemy occupation AND wild occupation—no duplicate `wild_occupation_by` field!), and `orbital_controller` (`sys.orbital_control_by`). Landing legality checks `effective_defender = surface_controller.unwrap_or(legal_owner) != attacker` (enabling self-liberation!). Peace treaty cleans ALL campaigns, `orbital_control_by`, and `surface_controller` for the concluded war pair. `VOID_SWARM_POLITY_ID` retains its dedicated bio-devour & fleet-liberation rules untouched. |
| **Codex B4** | `BLOCKER` | Per-wave linear PD splitting (`D_w`) with constant `E_w` lets 1,000 × 1-man micro-waves bypass 96% of PD interception (`480` -> `20` dead) | **Accepted & Fixed (§3.1 A3)**: **Merge-then-Intercept-then-Largest-Remainder!** Group all arriving waves per `(target_ship_id, side, day, armor_tier)` into ONE aggregate batch `N_batch`, compute total `D_batch` (deducting escort PD from a per-system per-day shared PD pool so no escort protects 2 ships twice) and batch protection `E_batch` scaled strictly by batch shuttle count/heads (never flat per wave), compute ONE `dead_batch` in `i128` + cross-day remainder, and distribute `dead_batch` back to source slices via exact **Largest Remainder Method**. Verified by split/permutation/merge invariance property test! |
| **Codex B5 + Party A-B2** | `BLOCKER` | `wild_factions.rs:291-332` deletes ships directly on enclave purge & `ship_cohorts.rs:895-910` skips non-civilized hulls, causing a human `OriginCohort` black hole if a Wild Faction captures a human Titan | **Accepted & Fixed (§3.1 A4 & §3.2)**: (1) Route EVERY ship deletion (combat, scuttle, enclave purge, decommission) through ONE mandatory `finalize_ship_removal(world, ship_id, reason)` that settles active boardings, pending waves, `cell_cohorts`, and `ship_cohorts` first. (2) When a Wild Faction (`uses_human_population == false`) captures a human ship, **never park human cohorts on a non-human hull**: apply `15%` capture/evacuation casualties via `apply_cohort_casualties_by_origin` and immediately return `85%` lifeboat survivors straight to each `origin_planet_id`'s `PlanetPopPool` (keyed by planet, immune to original polity defeat!). Wild Warhulks carry **0** human cohorts (`0 persons` drift guaranteed!). |
| **Codex B6** | `BLOCKER` | Flat `attacker_lots` lacked per-cell spatial position, allowing attackers from Titan Deck `-2` to teleport into `CitadelBridge` on Deck `0` in 1 day | **Accepted & Fixed (§3.1 A4)**: Track troops strictly **per `cell_id`** (`attacker_by_cell: BTreeMap<u8, Vec<GroundUnitSlice>>`, `defender_by_cell: BTreeMap<u8, Vec<GroundUnitSlice>>` synced with `cell_cohorts`). Resolve daily in 3 deterministic phases: **(1) Edge Movement** along `BoardingGraph` (horizontal + `ServiceTrunk`/breached vertical shafts; newly landed waves spawn ONLY at `entry_face.cell`, never `enclosed_core`), **(2) Simultaneous Per-Cell Combat** (`resolve_front_round(CombatTheater::ShipCorridorZeroG)`), **(3) Atomic Control Commit**. |
| **Codex M1 + Party A-B4** | `MAJOR` | 1-man boarding abuses 15% friendly-fire auto-suppression; uninstalled shield/PD falsely triggers boarding | **Accepted & Fixed (§3.1 A1 & A3)**: Distinguish **uninstalled** (`max == 0`) from **combat-disabled** (`max > 0 && cur == 0`). Auto-suppression requires `attacker_interior_heads >= 500` AND (`seized_cells_pct >= 15%` OR explicit `SuppressAndDock` doctrine), caps at `10` days per campaign, sets friendly hull dmg to `35%` (not `15%`), and simultaneously degrades boarded ship's outgoing gunfire by `-35%` to `-60%` when interior combat rages. |
| **Codex M2** | `MAJOR` | Rival 3rd-party attacker could hijack Campaign A's boarding; `TradePact` falsely treated as military alliance | **Accepted & Fixed (§2.3 & §3.1 A3)**: Freeze `primary_attacker_polity` on campaign creation. `DispatchBoardingWave` authorizes ONLY `primary_attacker_polity` / co-belligerent formal war allies (NOT `TradePact` alone, NEVER a polity hostile to `primary_attacker_polity`) for `Attack`, and `defender_polity` / formal war allies for `Defend`. Every `GroundUnitSlice` stores `owner_polity` so allied reinforcements return cleanly to their own fleet on conclusion. |
| **Codex M3 + Party A-M2** | `MAJOR` | Day-0 empty `attacker_by_cell` while Wave 1 is in transit triggers instant Repel; AI over-scuttling kills capture rate; terminal priority collisions | **Accepted & Fixed (§3.1 A4)**: Explicit campaign phase machine `Approaching -> Established -> Resolving -> Closed` (empty interior NEVER repels while `Approaching`). Single-commit deterministic terminal priority: `ShipDestroyed > ScuttleDisarmed > ScuttleDetonated > Captured > Repelled > HardCapTimeout`. `ScuttleCharge` requires holding a `CitadelBridge`/`EnergyPool`, `3`-day fuse, and AI only triggers rarely (`<= 20%` on `Titan` or `Gen.5+` secret flagship at `war_support >= 80%`). |
| **Codex M4 + Party A-M1** | `MAJOR` | `military.rs:4254` repeats starbase war-score on `next_hp == 0`; 180d blockade collides with 180d task abort; AI needs 1–2 hop relief dispatch | **Accepted & Fixed (§3.1 A3 & §3.3)**: Emit `StarbaseFall` ONLY when `old_hp > 0 && next_hp == 0`; deduplicate war-score via `(war_epoch, scorer, target_id, event_kind)`. Separate `Assemble` (`90d`), `Blockade` (`180d` attrition trigger), and `Landing` (`180d` surface combat) timeouts, with peace-protection during active invasions (`<= 90d`) and 2-failure limited-peace fallback. Add `BoardingDistress` event pulling idle friendly relief fleets within `1–2` hops! |
| **Codex M5 + Party A-M3** | `MAJOR` | Existing `wild_factions.rs:1126` drains corruption at `6,500`, blocking `7,500` uprising; Starweave initial 6 ships + 1,800 garrison uncounted in `ark_souls`; Silicant/Starweave may never fire in balanced/low-tech seeds | **Accepted & Fixed (§3.4 D1)**: Replace old `6,500` passive drain directly with **Surface Rift Uprising** at `corruption_bp >= 6,500` (consuming `4,500` + `360d` immunity cooldown). Initialize Starweave souls honestly as `18,000 = free + committed + lost` (accounting for initial 6 ships + 1,800 garrison from Day 1; zero free growth!). Give Silicant dual trigger (`Gen.4+` OR `>= 2` volcanic/mineral worlds without pact after Y26) and Starweave dual trigger (`>= 24%` galaxy share OR `>= 1.45x` median civ systems after Y15), without ever minting free stock! |
| **Codex M6** | `MAJOR` | 2 wild crusades + Swarm wake immediately creates 3 fronts; concurrent invaders bypass single-colony Y045 guard | **Accepted & Fixed (§3.4 D2)**: Integer **half-slot** `CrisisDirector` (`max_crisis_half_slots = 4`: Swarm = `2`, major Wild Crusade = `2`, Starweave Strike = `1`; reserve `2` half-slots at Y43+ for Swarm, gracefully pause new expansion on overflow without forced peace). Re-check `target_polity_remaining_operational_planets > 1` atomically **at capture-commit time** before Y045 (closing the concurrent two-invader race!). |
| **Codex M7 + Party A-M4** | `MAJOR` | `SetShipBoardingDoctrine` ambiguous target; missing `campaign_id`; AI bypassed `SeatCommand`; `VentFrontline` spam exploit | **Accepted & Fixed (§2.3 & §3.1 A4)**: Mutually exclusive `BoardingDoctrineTarget::Ship(ShipId) | Fleet(FleetId)`; mandatory `campaign_id` + `heads > 0`; route ALL AI boarding launches/waves through standard `SeatCommand` execution; `VentFrontline` disables vented cell for `10d`, burns `5%` ship supply for repressurization, has `12d` cooldown, and reuses existing `ground_warfare.rs:800-808` `11_000 / 3_500 bp` vacuum combat multipliers (`m2`) plus bounded suffocation (`3%/d`, half for `BreachAssault`). |
| **Codex m1 & m2 + Code Identifiers** | `MINOR` | `SporeWaaagh` violates pure in-universe naming; duplicate vacuum penalty; Context Pack identifier drift vs `fdad1ae` | **Accepted & Fixed**: Renamed to **`SporeCrusade`** (100% original StarCompany terminology); eliminated duplicate vacuum penalty; audited and standardized EVERY struct/enum identifier strictly to `fdad1ae` source (`DeckLayout`, `PointDefenseCluster`, `LightReconPdPod`, `shield_pool_milli`, `face_hp_bp`, `CombatTheater::ShipCorridorZeroG`, `ExoHazmatRanger`, Titan `[1, 0, -1, -2]`, `FaceId { cell, dir }`, `exposed_faces_set`, `build_3d_structural_edges`). Network/JSON views emit `Vec<u8>` / `Vec<FaceId>` instead of raw `u128` (`RFC 8259` safe). |
| **Scope Pruning (Both Reviews)** | `PRUNING` | Prune over-engineered v1 bloat to maximize clarity & reliability | **Adopted**: (1) Keep **2 sharp, orthogonal strategies per boarding dimension** in MVP; (2) Fold Silicant tribute truce into existing `InteractWildFaction` (`action: "relic_tribute_truce"`); (3) Defer emergency naval-crew planetary landings so professional ground troops & transport fleets retain full strategic weight; (4) Build `crisis_budget.rs` in Phase 3 (not Phase 0). |

*(Substantive Minority Dissent Preserved: Party A initially proposed an emergency surplus-`NavalCrew` planetary landing fallback at 65% strength to prevent AI invasion deadlocks; Codex argued this undermines professional ground troop scarcity. **Resolution**: Defer crew-landing fallback in Phase 1 and rely on persistent `InvasionTask` embarkation + blockade attrition + 2-failure limited-peace fallback; re-evaluate ONLY if Phase 1 5-seed 100-year benchmarks reveal genuine war-deadlock regressions.)*

---

## 2. Final Unified Architecture & Exact `fdad1ae` Module Contracts

### 2.1 Daily Tick Execution Sequence (Strictly 0-Lua, Target Overhead `<= 0.897 ms/day` avg)

```text
  Player / AI Sovereign / Wild Expedition Director
                        │
                        ▼ SeatCommand (authoritative validate -> atomic commit)
  ┌─────────────────────────────────────────────────────────────────────────┐
  │ 1. military.rs (Rayon par_iter -> sorted commit)                        │
  │    - Fleet arrival updates live per-system fleet index                  │
  │    - Naval gunfire: shield_pool_milli==0, face_hp_bp<5000, 3d <2% stall │
  │    - Conditional boarding suppression (only >=500 interior & >=15%/doc) │
  │    - Starbase old_hp>0 && next_hp==0 -> emits DayWarEvent::StarbaseFall │
  │    - Any ship kill -> finalize_ship_removal() BEFORE asset unregister   │
  ├─────────────────────────────────────────────────────────────────────────┤
  │ 2. force_transfer.rs (Zero-Mirror Atomic Two-Phase Transaction Layer)   │
  │    - Operates directly on existing PlanetPopPool + ship_cohorts +       │
  │      ship_ground_slices + cell_cohorts + planet_forces                  │
  │    - Detached slices exist ONLY on active boarding/landing campaigns    │
  ├─────────────────────────────────────────────────────────────────────────┤
  │ 3. boarding_combat.rs  <── ship/boarding_graph.rs (cached u64/u128)     │
  │    - Iterates ONLY active_boardings (O(active), 0 cost on quiet days)   │
  │    - Phase 1: Batch-merged external reinforcement waves + shared PD     │
  │    - Phase 2: Per-cell movement along 3D DeckLayout / ServiceTrunk      │
  │    - Phase 3: Simultaneous per-cell ShipCorridorZeroG combat            │
  │    - Phase 4: Single-commit terminal priority -> conclude_boarding()    │
  ├─────────────────────────────────────────────────────────────────────────┤
  │ 4. ground_warfare.rs  +  occupation.rs (Single Derivation Point)        │
  │    - Orbital blockade attrition (180d -> -35%) & limited bombardment    │
  │    - Surface combat strictly on detached camp.attacker_slices           │
  │      (progress requires alive_attackers > 0 && control_power > 0)       │
  │    - derive_occupation(sys_id) ONLY on dirty systems; Swarm excluded    │
  │    - Deduplicated war_score (war_epoch, scorer, target_id, event_kind)  │
  ├─────────────────────────────────────────────────────────────────────────┤
  │ 5. wild_factions.rs  <── crisis_budget.rs  <── void_swarm.rs            │
  │    - 4 asymmetric ecological invasions + non-human wild ship garrisons  │
  │    - Half-slot CrisisDirector (max 4 half-slots, Y43 Swarm reserve)     │
  │    - Commit-time Y045 last-colony survival guard                        │
  ├─────────────────────────────────────────────────────────────────────────┤
  │ 6. ai.rs (Event-Driven Daily React + Rayon Monthly Planner)             │
  │    - Consumes DayWarEvents -> emits standard SeatCommands (boarding,    │
  │      1–2 hop relief waves, InvasionTask handoffs, enclave crusades)     │
  └─────────────────────────────────────────────────────────────────────────┘
                        │
                        ▼ SeatView (JSON-safe Vec<u8>/Vec<FaceId>) + diff_seat_views
```

### 2.2 Exact Source Files & Contracts (Verified Against `fdad1ae`)

| Module | File Path | Exact Responsibilities |
|---|---|---|
| **3D Boarding Graph** | `crates/sc-core/src/v2/ship/boarding_graph.rs` *(new)* | Builds & caches blueprint-versioned 3D `BoardingGraph` directly from `DeckLayout`, `exposed_faces_set`, and `build_3d_structural_edges` (Titan decks `[1, 0, -1, -2]`, preserving Titan cell `#15` shaft link). Internal `u64` (60 cells) & `u128` (94 faces indexed deterministically from sorted `Vec<FaceId>`); `LegacyTopologyV1` adapter ensures 100% connected graph for legacy hulls. |
| **Atomic Force Transfer** | `crates/sc-core/src/v2/force_transfer.rs` *(new)* | Pure transactional helpers (`detach_ship_slices_for_boarding`, `detach_fleet_slices_for_landing`, `commit_wave_casualties_and_land`, `return_slices_to_ship_or_planet`, `finalize_ship_removal`). Zero mirror tables; exact TigerBeetle two-phase discipline (every detached slice commits or rolls back exactly once). |
| **Single-Source Occupation** | `crates/sc-core/src/v2/occupation.rs` *(new)* | `derive_occupation(world, sys_id)`, `clear_war_pair_occupations(world, pol_a, pol_b)`, `award_unique_war_score(world, war_epoch, scorer, loser, target_id, event_kind, delta_bp)`. Removes direct `sys.occupied_by` writes from `military.rs:4251` and `ground_warfare.rs:2328` while explicitly exempting `VOID_SWARM_POLITY_ID`. |
| **Crisis Half-Slot Director** | `crates/sc-core/src/v2/crisis_budget.rs` *(new, Phase 3)* | `CrisisMode` (`Staggered | Concurrent | Sandbox`), integer half-slot allocator (`max_crisis_half_slots = 4`), Y43 Swarm reservation, commit-time Y045 last-colony guard. |
| **Multi-Deck Boarding** | `crates/sc-core/src/v2/boarding_combat.rs` *(upgrade)* | 4-phase state machine (`Approaching/Established/Resolving/Closed`), per-cell `attacker_by_cell` / `defender_by_cell`, batch-merged PD interception with Largest Remainder, 4 lean 2-option doctrines, `VentFrontline`/`SealCore`/`ScuttleCharge`, single exit `conclude_boarding_campaign`, wild ship garrison bridge (`wild_ship_garrison_units`). |
| **Ground Warfare & AI Tasks** | `crates/sc-core/src/v2/ground_warfare.rs` *(upgrade)* | Detached `camp.attacker_slices`, self-liberation allowed (`effective_defender != attacker`), `control_power > 0` gate, orbital blockade/bombardment, persistent `InvasionTask` AI state machine (`Recruit..Release`), single exit `conclude_ground_campaign`. |
| **Wild Deep-Space Invasions** | `crates/sc-core/src/v2/wild_factions.rs` *(upgrade)* | Dynamic ecological ship/army budgets, 4 asymmetric invasion arcs (`SporeCrusade`, `RiftIncursion`, `RelicCrusade`, `ProphecyStrike`), honest Starweave `free/committed/lost` soul accounting, `relic_tribute_truce` inside `InteractWildFaction`, enclave purge via `finalize_ship_removal`. |
| **Naval Combat & Hooks** | `crates/sc-core/src/v2/military.rs`, `ship_cohorts.rs` | `DayWarEvents`, `old_hp > 0 && next_hp == 0` starbase trigger, 3-day `<2%` armor-stall tracker, conditional boarding suppression, exhaustive `verify_ship_cohort_conservation` including detached boarding/landing slices. |
| **Commands, Lua & Views** | `types.rs`, `engine.rs`, `projection.rs`, `sc-script/src/v2.rs`, `v2_rules.lua`, `v2_ai.lua`, `sc-cli/src/render.rs` | 5 lean `SeatCommand`s (reusing `InteractWildFaction`), `#[serde(default)]` Lua configs, JSON-safe `SeatView` (`Vec<u8>` / `Vec<FaceId>`), `diff_seat_views`, CLI parity. |
| **Visual-First UI** | `web/js/ship_deck_svg.js`, `web/js/ship_cutaway_tabs_ui.js`, `web/js/ground_wild_ui.js`, `web/js/galaxy_v2_map.js` | 3D multi-deck boarding overlay (breach faces, per-cell control tint, depressurized cells, vertical shafts, incoming relief arrows, 1-click relief & emergency buttons), orbital-vs-occupied system badges, 4-faction invasion strip. |

### 2.3 Exact `SeatCommand` Contract (5 Focused Additions, Mutually Exclusive & Version-Safe)

1. **`SetShipBoardingDoctrine`**:
   - `target: BoardingDoctrineTarget` (`Ship { ship_id: ShipId }` **XOR** `Fleet { fleet_id: FleetId }`)
   - `ext_offense: BoardingExtOffense` (`ForceBreach` | `SuppressAndDock`)
   - `int_offense: BoardingIntOffense` (`SpearheadCore` | `MethodicalClear`)
   - `ext_defense: BoardingExtDefense` (`PointDefenseScreen` | `EscortIntercept`)
   - `int_defense: BoardingIntDefense` (`BulkheadHold` | `CounterSortie`)
2. **`RequestBoardingSupport`**:
   - `campaign_id: String`, `target_ship_id: ShipId`, `side: BoardingSide`, `desired_heads: i64` (`> 0`), `expiry_day: u64`
   - Broadcasts an allied distress request visible to allies & AI 1–2 hop relief planners (never conscripts allies).
3. **`DispatchBoardingWave`**:
   - `campaign_id: String`, `target_ship_id: ShipId`, `source_fleet_id: FleetId`, `source_ship_id: Option<ShipId>`, `side: BoardingSide`, `unit_kind: Option<String>`, `heads: i64` (`> 0`), `entry_face_idx: Option<u8>`
   - Validates `source_fleet_id` ownership, same system, `travel_days_left == 0`, frozen campaign authorization (`primary_attacker_polity` / war ally for `Attack`; `defender_polity` / war ally for `Defend` — never `TradePact` alone, never hostile 3rd party), daily source launch throughput & entry-face docking throughput, and atomically detaches real slices via `force_transfer.rs`.
4. **`TriggerBoardingEmergency`**:
   - `campaign_id: String`, `target_ship_id: ShipId`, `action: BoardingEmergencyAction` (`VentFrontline` | `SealCore` | `ScuttleCharge`), `deck_z: Option<i8>`
   - Defender-only; enforces cooldowns, supply/disabling costs, and citadel/power ownership checks.
5. **`SetOrbitalOperation`**:
   - `system_id: SystemId`, `stance: OrbitalStance` (`BlockadeOnly` | `SelectiveBombard` | `HeavySiege`)
   - Requires `sys.orbital_control_by == Some(polity_id)`.

*(Existing `InteractWildFaction` gains `action: "relic_tribute_truce"` for Silicant peace/tech negotiation; existing `LaunchMarineBoardingAssault` and `LaunchPlanetaryInvasion` remain fully compatible and route internally through the same atomic detachment & `Approaching` state machine!)*

---

## 3. Hardened Core Algorithms & Provable Invariants

### 3.1 Section A — 3D Multi-Deck Boarding & Batch-Merged External Reinforcements

#### A1. Three-Layer Boarding Qualification (Eligibility → Entry Capability → AI Utility)
1. **Layer 1 — Combat Window (Distinguishing Uninstalled vs Combat-Disabled)**:
   - `shield_disabled`: `max_shield_pool_milli > 0 && deck_runtime.shield_pool_milli == 0`
   - `surface_breached`: any exposed `FaceId` explicitly recorded in `face_hp_bp` with `hp_bp < 5_000` (missing entries default to `10_000` intact!) OR legacy `airlock_breached_for_boarding`
   - `hull_worn`: `hp_milli * 10_000 <= max_hp_milli * 8_500`
   - `gunfire_stall`: `>= 3` consecutive active combat days with `< 200 bp` (`< 2%`) hull damage per day
   - `compromised_mobility_or_pd`: `immobilized_for_boarding`, fuel `<= 15%`, `max_pd > 0 && active_pd == 0`, or (`uses_human_population && crew_assigned < crew_min`)
2. **Layer 2 — Entry Capability**:
   - Standard compromised entry requires any Layer-1 window + `>= 1` intact shuttle/craft source;
   - **Force-Entry** against an intact hull requires `>= 1` intact `AssaultShuttleHangar` or `ExternalCraftDockRack` (or boarding-specialist wild faction) and suffers full un-suppressed outer PD screen.
3. **Layer 3 — AI Utility Score & Mutual Wild-Human Eligibility**:
   - Eligibility checks `faction_combat_capabilities(att).can_board && faction_combat_capabilities(def).can_be_boarded` (NO longer skipping wild factions!).
   - Pure-integer utility: `U = (P_cap * prize_value / 10_000) + disabled_firepower - expected_losses * unit_cost - landing_opportunity_weight * heads_committed`.
   - **Auto-Suppression Anti-Exploit Gate**: Attacker fleet gunfire on a boarded hull switches to `35%` hull dmg + `1.8x` outer PD/engine suppression **ONLY IF** the attacker holds `>= 500` live interior heads AND (`seized_pct >= 15%` OR explicit `SuppressAndDock`), capped at `10` days per campaign; meanwhile, any boarded ship with `>= 500` enemy boarders inside suffers `-35%` (or `-60%` if `EngineRoom`/`CitadelBridge` contested) outgoing main-gun effectiveness.

#### A2. Cached 3D `BoardingGraph` (`ship/boarding_graph.rs`)
- Cached per `(blueprint_id, layout_version)` (zero per-day graph rebuilds):
  - Cells `0..N` (`Small 6`, `Medium 18`, `Capital 36`, `Titan 60`), bitsets in `u64` internally (`Vec<u8>` in JSON `SeatView`).
  - Exposed faces sorted deterministically from `exposed_faces_set(&layout)` (`22 / 42 / 66 / 94` faces), indexed `0..F`, bitsets in `u128` internally (`Vec<u8>` in JSON `SeatView`).
  - **Enclosed core cells** (`Capital 2`, `Titan 6`) map to **0** exposed faces and are strictly unreachable by direct external insertion.
  - Edges from `build_3d_structural_edges`: horizontal orthogonal edges (`rate = 10_000 bp`), vertical edges through `ServiceTrunk` (`rate = 13_500 bp`), solid vertical bulkhead drill edges (`rate = 6_500 bp`, requiring `BreachAssault` / `GenePaladin` / `TunnelSapper` / Wild shock unit or `+2d` breach delay).
  - Wild hulls without human `NavalCrew` instantiate deterministic non-human defenders via `wild_factions::wild_ship_garrison_units(kind, hull_class)` distributed across `CitadelBridge` / `EngineRoom` / `SpaceBay` cells so wild hulls are real multi-deck fights, never empty 1-day walkovers.

#### A3. Split-Invariant Batch-Merged External Reinforcement Waves (Closes Codex B4!)
- **Daily Launch & Entry Caps**:
  - Per source ship daily launch cap: `LaunchCap(s) = 2_500 * hangars + 1_200 * dock_racks + 400 * intact_hull`.
  - Per entry `FaceId` daily docking cap: `3_000` heads/day.
  - Mid-battle arrivals: Because `military::step_military_day` runs before `boarding_combat::step_boarding_combat_day`, newly arrived friendly fleets (including 1–2 hop AI relief fleets responding to `BoardingDistress`!) can dispatch waves on their arrival day (with AI commands submitted at end of day arriving next tick deterministically).
- **Anti-Split Batch Interception Math (Provably Invariant Under Arbitrary Wave Splitting/Ordering!)**:
  1. Per `(target_ship_id, side, day, shuttle_armor_tier)`, merge all arriving waves $w \in B$ into ONE batch: $N_{\text{batch}} = \sum_{w \in B} N_w$.
  2. Compute total enemy outer defense $D_{\text{batch}}$:
     - For `Attack` waves: target ship's surviving `PointDefenseCluster` + `LightReconPdPod` (modified by `BoardingExternalDefense`) PLUS friendly escort PD drawn from a **per-system per-day shared escort PD pool** (deducted once per day across all defended ships in that system so escorts never clone firepower!).
     - For `Defend` relief waves: attacker fleet's outer PD screen; docking at an intact friendly airlock gets `0.65x` interception, whereas **Reverse Counter-Breach** through a contested/attacker-held face takes `+1_500 bp` penalty.
  3. Compute batch shuttle protection $E_{\text{batch}}$ **strictly proportional to `N_batch` and tier armor rating** (e.g. `E_batch = N_batch * tier_armor_per_head / 100`, NEVER a constant per wave!).
  4. Compute ONE batch loss in `i128` with cross-day remainder `rem`:
     $$\text{loss\_bp} = \text{clamp}\left(\left\lfloor \frac{10000 \cdot D_{\text{batch}}}{\max(1, D_{\text{batch}} + E_{\text{batch}})} \right\rfloor, \; 200, \; 4800\right)$$
     $$\text{dead}_{\text{batch}} = \left\lfloor \frac{N_{\text{batch}} \cdot \text{loss\_bp} + \text{rem}}{10000} \right\rfloor, \quad \text{rem} \leftarrow (N_{\text{batch}} \cdot \text{loss\_bp} + \text{rem}) \bmod 10000$$
  5. Distribute `dead_batch` across waves $w \in B$ (and across `(origin_planet, unit_kind)` slices within each wave) using deterministic **Largest Remainder Method** (tie-broken by sorted `(source_ship_id, origin_planet, unit_kind)`).
  - **Mathematical Guarantee**: Sending `1 × 1,000` heads or `1,000 × 1` heads on the same day produces the **exact same `dead_batch`** (`480` vs `480`), verified by dedicated unit property tests!

#### A4. Spatial Per-Cell Interior Resolution, Emergency Actions & Single-Commit Terminal State Machine (Closes Codex B6 & M3!)
- **Campaign Lifecycle**: `Approaching` (initial Wave 1 in `pending_waves`; empty interior NEVER repels) → `Established` (first wave landed at `entry_face.cell` into `attacker_by_cell`) → `Resolving` (active combat) → `Closed` (terminal exit executed **exactly once**).
- **Daily 3-Phase Interior Step**:
  1. **Phase 1 — Spatial Movement (No Teleporting!)**:
     - Landed reinforcements spawn strictly in `entry_face.cell` (adding to `attacker_by_cell[cell]` or `defender_by_cell[cell]`).
     - Troops in any non-contested friendly-held cell advance deterministically along shortest unblocked `BoardingGraph` edges toward contested frontline cells (attackers toward `citadel_mask`/`power_engine_mask` under `SpearheadCore`, or nearest defender cell under `MethodicalClear`; defenders toward contested breaches under `CounterSortie`, or holding choke/core under `BulkheadHold`). Blocked by `sealed_mask` and unbreached vertical bulkheads!
  2. **Phase 2 — Simultaneous Per-Cell Combat**:
     - Every contested cell `c` resolves `ground_warfare::resolve_front_round(CombatTheater::ShipCorridorZeroG, vacuum_toxic = is_depressurized(c), ...)` using ONLY `attacker_by_cell[c]` and `defender_by_cell[c]`.
     - **Vacuum / Venting (`m2` & `A-M4`)**: Reuses existing `ground_warfare.rs:800-808` `11_000 / 3_500 bp` vacuum combat multipliers (no double penalty!) plus `3%/day` suffocation loss on unsealed units (`1.5%/day` for `BreachAssault` emergency seals; `0%` for `ExoHazmatRanger`, `GenePaladin`, `Silicant*`). `VentFrontline` requires non-core cell, disables cell function for `10d`, consumes `5%` ship supply, cooldown `12d`.
     - **Progress Update**: `K = 2_800 bp` (scaled by edge transit rate & Day-15 `+8%/d` escalation up to `2.5x`); `delta_p = clamp(K * (A_c - D_c) / max(1, A_c + D_c), -K, K)`. Strictly requires `alive_att_c > 0` for `delta_p > 0`! Uncontested cell with `alive_att_c > 0 && alive_def_c == 0` advances `+3_500 bp/day` (`seized` at `10_000 bp`); defender pushes back to `0 bp` to reclaim cell.
  3. **Phase 3 — Atomic Control Commit & Single-Commit Terminal Priority**:
     - Update `seized_mask`; increment `hold_objectives_days` ONLY while attacker holds `citadel_mask` AND `>= 1` `power_engine_mask` cell (or `>= 70%` cells when blueprint lacks bridge/engine).
     - Evaluate terminal triggers in strict deterministic priority (committing AT MOST ONCE via `conclude_boarding_campaign`):
       1. `ShipDestroyed` (`hp_milli <= 0` — also invoked proactively by `finalize_ship_removal`)
       2. `ScuttleDisarmed` (if `scuttle_fuse_days > 0` and attacker seized all `citadel_mask` cells -> cancels fuse!)
       3. `ScuttleDetonated` (`scuttle_fuse_days == 0` after 3-day countdown -> destroys hull cleanly)
       4. `Captured` (`hold_objectives_days >= 3` OR (`defender_armed_total == 0 && attacker_seized_any_objective`))
       5. `Repelled` (`phase != Approaching && attacker_total_interior == 0 && pending_attack_waves == 0`)
       6. `HardCapTimeout` (`days_elapsed >= tier_cap` [`15/25/35/50d`, never reset by reinforcements!] OR `stall_days >= 15` -> orderly evacuation to surviving friendly ships in system, or surrender into `Prisoner` custody if cut off).

### 3.2 Section B — Zero-Mirror Atomic Population & Ship-Removal Conservation (`force_transfer.rs`)

- **Exhaustive Human Natural-Person Buckets (Verified After Every Command & Month)**:
  1. `PlanetPopPool.ground_garrison_persons` == `Σ planet_forces[p].garrison` + `Σ planet_forces[p].training` + `Σ active_campaigns[p].attacker_slices` (human)
  2. `PlanetPopPool.assigned_ship_persons` == `Σ ship_cohorts[s]` (human ships) + `Σ active_boardings[s].pending_waves` (human) + `Σ active_boardings[s].attacker_by_cell` (human)
  3. On `DeckLayout` ships, `ship_deck_states[s].cell_cohorts` sums atomically with `ship_cohorts[s]` on every detach/dock/casualty/capture!
- **Unified `finalize_ship_removal(world, ship_id, reason)`**:
  - Called by `military.rs` combat kills, `boarding_combat.rs` scuttling, `wild_factions.rs` enclave purge, and ship decommissioning BEFORE removing `ship_id` from `world.assets.ships`:
    1. If `ship_id` has an active boarding campaign -> calls `conclude_boarding_campaign(ShipDestroyed)` (retires onboard defenders & `attacker_by_cell`, returns still-in-transit `pending_waves` to surviving source ships or retires if source dead);
    2. If `ship_id` was a source ship for pending boarding waves on ANOTHER ship -> clears `source_ship_id` cleanly (in-transit wave still lands or diverts on arrival without panic);
    3. Retires any remaining human `ship_cohorts` / `ship_ground_slices` via `apply_cohort_casualties_by_origin`;
    4. Removes `ship_deck_states[ship_id]` and unregisters ship.
- **Wild Ship Capture Rule (`0` Human Black Hole)**:
  - When a non-human Wild Faction captures a human ship, surviving human crew/civilians take `15%` evacuation casualties (`apply_cohort_casualties_by_origin`) and `85%` return immediately to their exact `origin_planet_id`'s `PlanetPopPool` (`assigned_ship_persons -= survivors`), leaving the captured Wild Warhulk 100% free of human cohorts forever!

### 3.3 Section C — Single-Source Occupation (`occupation.rs`) & Persistent AI `InvasionTask`

- **Three Orthogonal State Relations**:
  - `pl.owner_polity` (`legal_owner`): Legal sovereignty (changes ONLY on peace treaty annexation or colonization).
  - `pf.surface_controller` (`Option<PolityId>`): Current military occupier of the planet surface (human enemy OR wild faction; `None` = controlled by `legal_owner`).
  - `sys.orbital_control_by` (`Option<PolityId>`): Current controller of orbit after starbase falls (`old_hp > 0 && next_hp == 0` -> emits `StarbaseFall`, awards deduplicated `+500 bp` war score).
- **Single Derivation `derive_occupation(world, sys_id)`** (exempting `VOID_SWARM_POLITY_ID`):
  - Let `P(s)` = operational planets in `s` belonging to enemies (or unpurged wild enclaves).
  - `P(s) == ∅`: `starbase_hp == 0 && orbital_control_by == Some(att)` => `sys.occupied_by = Some(att)`.
  - `P(s) != ∅`: `sys.occupied_by = Some(att)` **IFF** `orbital_control_by == Some(att)` AND every `p ∈ P(s)` has `effective_controller(p) == att`!
  - **Self-Liberation Unlocked**: `LaunchPlanetaryInvasion` checks `effective_defender(p) = pf.surface_controller.unwrap_or(pl.owner_polity) != attacker`, allowing any empire (or ally) to invade and liberate its own wild-occupied or enemy-occupied colony!
  - **Peace Treaty Cleanup**: `clear_war_pair_occupations(world, pol_a, pol_b)` terminates all active ground/boarding campaigns between `(pol_a, pol_b)`, clears `orbital_control_by` and partial `surface_controller` for non-annexed systems, and preserves capital non-annexation / `DefeatInvader` / `Vassalize` rules verbatim!
- **Persistent AI `InvasionTask` (`Recruit -> Assemble -> Embark -> Transit -> SuppressOrbit -> Land -> Sustain -> Garrison -> Release`)**:
  - Max `2` tasks per polity (1 war front + 1 wild enclave purge/liberation); locks assigned fleet until `Land` handoff; selects theater-counter branches (`ExoHazmatRanger` for `vacuum_toxic`, `TunnelSapper` for `SubterraneanVaults`, `GenePaladin` for `Inversewake`, `HeavyArmor + Artillery` for `OpenPlains`).
  - Event-driven daily step consumes `DayWarEvents` (`FleetArrived`, `StarbaseFall`, `CampaignEnded`) -> launches `LaunchPlanetaryInvasion` on the exact day orbital control is achieved!
  - Separate timeouts: `Assemble` `90d`, `Blockade` `180d` (triggers `-35%` garrison supply decay), `Landing` `180d`; active landing protects war from premature AI white-peace for `90d`; 2 failed attempts fall back to target switch or limited/white peace.

### 3.4 Section D — Four-Faction Asymmetric Wild Invasions & Half-Slot `CrisisDirector`

- **Asymmetric Ecological Invasions (100% Original Names, Zero Free Stock Minting)**:
  1. **`IronfangHolds` (`铁牙孢子战帮` — `SporeCrusade`)**: Dynamic cap `12 + 3 * held_planets` (`<= 32` ships); triggered when `ecological_stock >= 2_000` & `momentum_bp >= 4_800` (from battle wreck salvage + frontier raids). Launches high-frequency boarding/ramming + Spore-Pod planetary landings (`IronfangMob + SlagLobber + Juggernaut`), holding `<= 8` worlds (`surface_controller = Some("ironfang_holds")`, yielding `+180 scrap/mo` while freezing human taxes without touching `PlanetPopPool`). Stagnation (`6m` without major win) triggers Tribal Splinter (`-12%/mo` stock + momentum crash).
  2. **`InversewakeCovenant` (`裂隙熵蚀战团` — `RiftIncursion`)**: Dynamic cap `10 + 3 * held_planets` (`<= 24` ships). **Replaces old `6,500` passive drain**: hitting `corruption_bp >= 6,500` consumes `4,500` corruption, sets `360d` cooldown, AND directly spawns a real **domestic surface uprising campaign** (`InverseHushZealot + RiftStalker + BoneGuard`) against local garrison! High galactic entropy launches Rift Crusade fleets with fear-aura boarding (`-25%` morale to non-immune troops; hard-countered by `GenePaladin` & `PurgeRiftCorruption`), holding `<= 5` worlds (`+150 entropy/mo`).
  3. **`SilicantConcord` (`硅枢铸炉修会` — `RelicCrusade`)**: Dynamic cap `10 + 2 * held_planets` (`<= 20` ships). Dual trigger: any MegaCorp reaches `Gen.4+` OR any polity holds `>= 2` volcanic/high-mineral worlds without an active Relic Forge pact after Y26. Launches vacuum-immune cyber-walker landings (`CyberGuard + AnvilWalker + SearAdept`) & blueprint-extraction boarding, holding `<= 4` worlds. Counterplay: `InteractWildFaction { action: "relic_tribute_truce" }` (SFC-conserved tribute -> truce + joint R&D) OR crush & purge enclave for massive material/FoM spoils.
  4. **`StarweaveCourt` (`织星古舟遗裔` — `ProphecyStrike`)**: Strictly conserved `ark_souls` initialized honestly (`18,000 = free + committed + lost`, accounting for starting 6 ships + 1,800 garrison; zero free growth!). Dual trigger: any human empire reaches `>= 24%` galaxy systems OR `>= 1.45x` median civ systems after Y15 (or provoked). Launches `<= 12` ultra-fast strike ships for **surgical flagship boarding raids** & hit-and-run planetary relic strikes (`0` permanent planets), cleanly withdrawing at `12m` or `15%` soul loss.
- **Half-Slot `CrisisDirector` (`crisis_budget.rs`, Lua-Configurable `Staggered | Concurrent | Sandbox`)**:
  - Default `max_crisis_half_slots = 4` (`VoidSwarm = 2`, major Wild Crusade = `2`, `Starweave` Strike = `1`).
  - At Y43+, reserves `2` half-slots for `VoidSwarm` (`BroodInvasion`); if already over-subscribed when Swarm wakes, freezes *new* wild expansions cleanly without artificial forced peace!
  - **Commit-Time Y045 Last-Colony Guard**: Before Y045 (`day < 16_200`), every wild planetary capture/uprising re-checks atomically at commit time that the defender still has `>= 2` un-occupied operational planets (preventing even concurrent two-invader extinction!).

---

## 4. Phased Implementation Plan & Non-Gameable Multi-Seed Acceptance Gates

| Phase | Scope | Mandatory Automated & Multi-Seed Benchmark Gates |
|---|---|---|
| **Phase 0** *(Closed Core Contracts)* | `force_transfer.rs` (zero-mirror atomic transfer + `finalize_ship_removal`), `occupation.rs`, `ship/boarding_graph.rs`, `#[serde(default)]` Lua configs (`v2_rules.lua` / `v2_ai.lua`). | Old SQLite save roundtrip passes; property tests for TigerBeetle single-commit/rollback, `0` drift on ship sink/purge/retreat; `0 HashMap/HashSet`, `0 f32/f64`; all 284 existing tests pass (updating only superseded starbase-only occupation assertions). |
| **Phase 1** *(Mandatory Ground Conquest & AI `InvasionTask`)* | Wire `occupation.rs`, detached `PlanetaryInvasionCampaign.attacker_slices`, self-liberation legality, `control_power > 0` gate, orbital blockade/bombardment, persistent event-driven AI `InvasionTask` + wild enclave crusades, `SetOrbitalOperation` CLI/UI. | Unit tests: uninhabited vs operational conquest, partial multi-planet peace cleanup, war-score dedup, self-liberation, 180d blockade attrition; **100y bench**: `human_landings >= 10`, `completed_conquests >= 15`, `0` bloodless annexations of operational planets, `>= 3` branches actively fighting, `0` drift. |
| **Phase 2** *(3D Multi-Deck Frequent Boarding & Live External Reinforcements)* | Full spatial per-cell 3D boarding (`Approaching->Closed`), batch-merged PD + Largest Remainder, 4 lean doctrines, `SetShipBoardingDoctrine`/`RequestBoardingSupport`/`DispatchBoardingWave`/`TriggerBoardingEmergency`, 1–2 hop AI relief dispatch, `ship_deck_svg.js` + `ship_cutaway_tabs_ui.js` + `sc-cli` + `ego-browser` QA. | Property test: `1×1000` vs `1000×1` wave split invariance; unit tests: no cross-deck teleporting, mid-battle newly-arrived fleet relief reversal, carrier retreat/sink zero-drift, vacuum multiplier reuse, scuttle 3d disarm, 3rd-party hijack blocked; **100y bench**: `boarding_campaigns >= 40`, `multi_deck_boardings >= 20`, `distinct_reinforced_campaigns >= 12` (both `att` & `def` waves `>= 8`, `mid_battle_arrival_waves >= 4`), `hull_captures >= 5`, `0` drift. |
| **Phase 3** *(Four-Faction Asymmetric Wild Invasions & `CrisisDirector`)* | Upgrade all 4 Wild Factions (`SporeCrusade`, `RiftIncursion`, `RelicCrusade`, `ProphecyStrike`) + `crisis_budget.rs` half-slot director + commit-time Y045 last-colony guard + UI/CLI + non-gameable benchmark telemetry. | Unit tests for all 4 invasion arcs, Starweave soul invariant, wild capture `0` human cohort drift, Y045 concurrent last-colony guard; **5-Seed 100y Benchmark (M1 Max Release, base seed + 4 extra seeds, + 1/4/8-thread bit-exact determinism check)**: every seed **`0 mCr` money drift, `0 persons` cohort drift**, `P95 <= 12.0 ms/day`, wall-clock `<= 420s`, Y045 all 7 civs alive; base + median across 5 seeds: Ironfang/Inversewake/Silicant each `>= 2` crusades/uprisings & `>= 1` surface battle/capture, Starweave `>= 2` surgical strikes with clean withdrawal, human `enclave_purges >= 1`, Void Swarm playable to `Purged`! |

---

## 5. Addendum (Codex-Vetted): Ship Interior Structure Intel, Boarding Mission Plans & Immersive Tactical Visuals

*(Vetted via quick blind Codex red-team check `codex_quick_intel_review.md`; integrated into Phase 2 alongside 3D Multi-Deck Boarding with zero violation of `vtruth`, SFC, `OriginCohort`, or `<= 0.897 ms/day` performance budgets.)*

### 5.1 Ship Interior Structure Intel & Fog-of-War (`ship_intel.rs`)

- **Core Separation Invariant (Historical Layout vs. Live Tactical Vision)**:
  - **`known_layout_mask: u64`** (persistent historical structure intel): Reveals compartment type, known corridors/shafts, and known emplaced defenses, enabling targeted breach `FaceId` routing (`+15%` breach bonus on known objective cells; `-15%` probing penalty evaluated **prior to movement** when pushing into an unknown cell).
  - **`visible_now_mask: u64`** (ephemeral live battle vision, recomputed from cells currently occupied by or 1-hop adjacent to active friendly boarding units / open hull breaches): **ONLY `visible_now_mask` reveals real-time enemy troops, live defense powered/active states, and live compartment damage!** Peacetime leaks and spies reveal *architecture*, never live enemy troop telepathy.
- **Three Intel Acquisition Channels (Zero Free Omniscience)**:
  1. **Peacetime Civilian Exposure (`PublicIntel`)**: Ships currently operating under `PortCommercialLease` / `ArmedMerchantCharter`, or docking at foreign ports with civilian-accessible `SpaceBay`s (`CommercialPromenade`, `CivilianHabitatCity`, `BulkCargoRacks`), automatically expose those civilian-accessible cells **plus strictly 1-hop whitelisted adjacent access corridors** (never recursive!) into public naval intel. *Strategic trade-off*: leasing your Capital ship in peacetime saves massive upkeep, at the cost of mapping your public decks to rival admiralties!
  2. **Naval Espionage Infiltration (`SeatCommand::InfiltrateShipIntel`)**: Polities pay an SFC-conserved espionage operation fee (`Polity -> Households`, e.g. `280 Cr` standard / `520 Cr` deep-core probe) targeting a rival **blueprint family** (or specific docked Capital/Titan):
     - Uses a persistent per-polity monotonic espionage sequence counter (`DetRng` anti-save-scum);
     - Cooldown (`180` days) grouped by **target blueprint family** (cannot bypass cooldown by probing sister ships);
     - Atomically debits fee + reveals `2–4` unrevealed structural/engineering cells (`EngineRoom`, `EnergyPool`, `CitadelBridge`, `OrdnanceMagazine`, or internal heavy defense locations) in `ClassIntel` / `ShipIntelDelta`.
  3. **Combat & Boarding Discovery**: External hull breaches reveal the breached cell; entering or fighting adjacent to any cell permanently sets its bit in `ShipIntelDelta` (and `ClassIntel` for immutable skeleton/fixed engineering rooms).
- **Sparse Storage & Refit Deception (`stale_intel`)**:
  - `PublicIntel`: sparse `BTreeMap<ShipId, u64>` (zero-mask entries omitted).
  - `ClassIntel`: sparse `BTreeMap<(PolityId, BlueprintId, u32 /* skeleton_rev */), u64>` (immutable hull skeleton & fixed engineering compartments only—single-ship refits never pollute sister ships!).
  - `ShipIntelDelta`: sparse `BTreeMap<(PolityId, ShipId), ShipIntelRecord { fitout_rev: u32, known_mask: u64, stale_spacebay_mask: u64 }>`. Whenever a ship performs `RefitShipInteriorFitOut`, its `fitout_rev` increments: enemy intel on fixed engineering rooms remains valid, while previously known `SpaceBay` cells automatically turn **`stale_intel`** (enabling wartime deception—e.g. refitting a formerly public `CommercialPromenade` into a hidden `HeavyMarineBarracks` kill-zone before war!).
- **Strict `vtruth` Zero-Cheat Guarantee**:
  - Both AI boarding planners and `SeatView` receive ONLY `KnownDeckGraph` / masked cell projections (`fog_unknown` cells omit compartment kind, defenses, and defenders completely in JSON payloads!). Verified by a dedicated unit invariance test: mutating all unrevealed enemy cells produces **bit-exact identical** AI commands and attacker `SeatView`.

### 5.2 Boarding Mission Plans (`BoardingMissionPlan` — Intent Decoupled from Execution)

- **SeatCommand Extension**: `LaunchMarineBoardingAssault` accepts optional `mission_plan: BoardingMissionPlan` (default `CaptureHull`), and `SetBoardingMissionPlan { campaign_id, target_ship_id, mission_plan }` allows switching mission intent mid-battle without cancelling existing damage, resetting demolition fuses, or duplicating extraction queues.
- **Execution Phase Machine**: `Approaching -> Assault -> ExecuteObjective -> Extracting -> Closed` (every extraction strictly routes through `force_transfer.rs` requiring a reachable controlled exit `FaceId`, live friendly receiving ship, and available docking throughput; sinking ships never auto-teleport trapped boarders!).
- **Four Distinct Tactical Mission Plans**:
  1. **`CaptureHull`（夺舰强占）**: Seize & hold `CitadelBridge` + primary `EngineRoom`/`EnergyPool` for `3` consecutive days (`72h`; losing control resets counter) -> intact ship capture.
  2. **`SabotageSpecial { target: SabotageTarget }`（特种破袭·炸完撤离）**: Target `EngineRoom` (cripple propulsion), `EnergyPool` (drop ship to `Emergency` power, shutting down `AutoSentryTurret`s & shields!), `OrdnanceMagazine` (destroy ammo & trigger capped `<= 3_500 bp` internal blast), or `CitadelBridge` (cripple fire control for `45d`). Requires `1` day of uncontested rigging on the target cell (interruptible if driven off), triggers one-shot sabotage damage, then automatically transitions to `Extracting` back to friendly ships! (Favorite doctrine of `StarweaveCourt` surgical strikes and outnumbered special-forces teams!)
  3. **`DestroyShip`（装药毁舰·内爆沉船）**: Seize `>= 2` core/engineering cells (`>= 1` on Small/Medium), rig demolition charges for `2` continuous days (interruptible), then trigger a `1`-day extraction fuse -> catastrophic internal detonation destroying an otherwise gunfire-proof Capital/Titan from within (any troops failing to extract before detonation suffer casualties cleanly via `finalize_ship_removal`!).
  4. **`DelayPinning`（牵制拖延·缠斗锁船）**: Hold breach perimeter & main arteries to lock enemy warp escape and suppress outgoing main guns (`-35%` fire rate). Re-validated **daily**: requires `attacker_interior_heads >= min_pin_heads(chassis)` (`Small: 200`, `Medium: 600`, `Capital: 2_000`, `Titan: 5_000`); warp-lock requires contesting/seizing an `EngineRoom` or `>= 25%` of cells; gun suppression and warp-lock are evaluated independently and never stack with duplicate effects (eliminates 1-man Titan locking!).

### 5.3 Internal Fortifications, Heavy Corridor Weapons & Immersive Multi-Deck Tactical UI

- **Deterministic Internal Defenses (Zero Micromanagement, Unified `effective_defense()`)**:
  - Derived cleanly from `DeckLayout` + sparse `ShipInternalDefenseState` (only destroyed/damaged overrides stored; `BlastBulkheadDoor` keyed by canonical edge `(min_c, max_c)`):
    1. **`BlastBulkheadDoor`** (on inter-cell edges, reinforced on `HoneycombCellDeck` & `CitadelBridge`): slows corridor advance & grants cover until breached;
    2. **`AutoSentryTurret`** (inside `ServiceTrunk`, `CitadelBridge`, `OrdnanceMagazine`, `EnergyPool`): automated suppressing fire, **directly coupled to `deck_runtime.power_gear`**—if attackers sabotage `EnergyPool` (`Emergency` power), every `AutoSentryTurret` immediately goes **`Unpowered`**!
    3. **`HeavyCorridorCannon`** (emplaced inside `HeavyMarineBarracks` & `CitadelBridge` approaches): heavy antipersonnel barricade gun devastating light infantry/mobs, countered by `BreachAssault` / `GenePaladin` / `SilicantAnvilWalker` / `IronfangJuggernaut`. **Replaces** the old flat abstract `HeavyMarineBarracks` defense multiplier so zero double-counting occurs!
    4. **`VentValve`** (on exposed non-core `SpaceBay`s): enables `TriggerBoardingEmergency::VentFrontline`.
  - **Strict Daily Resolution Order**: `(1) Power & Deck State -> (2) effective_defense() Evaluation -> (3) Movement & Corridor Combat -> (4) Sabotage/Capture/Extraction`. Both combat math and `SeatView` call the **exact same `effective_defense()` function**.
- **Immersive Zero-JS-Math Tactical SVG Rendering (`web/js/ship_deck_svg.js` + `ship_cutaway_tabs_ui.js`)**:
  - Computed **on-demand** in Rust ONLY for the currently inspected / active boarded ship (`ViewBoardingCellTactics`, zero daily sim overhead):
    - **Fog-of-War Layer**: `"fog_unknown"` cells render dark blueprint scan-hatch + `? 未侦明` (zero leaked compartment/troop data in JSON); `"stale_intel"` renders faded dashed ghost silhouette (`过时情报`); `"revealed"` shows full compartment artwork + live tactical overlay when in `visible_now_mask`.
    - **Colored Regular Troop Dots**: `att_dots: u8` (`0` when 0, quantized `1..=10` red/amber dots) and `def_dots: u8` (`0` when 0, quantized `1..=10` blue/cyan dots) clustered on opposing sides of contested cells so players immediately feel troop density and frontline push without reading tables!
    - **Elite Warband Icons (Independent from Regular Dots)**: Up to `3` crisp high-contrast SVG warband badges per cell for signature heavy/elite units — e.g. **👑 曜髓基因禁卫 (`GenePaladin`)**, **🛡 破壁突击队 (`BreachAssault`)**, **☢ 极境游骑兵 (`ExoHazmatRanger`)**, **🪓 铁牙巨无霸 (`IronfangJuggernaut`)**, **✦ 织星晶卫 (`StarweaveCrystalGuard`)**, **⚙ 硅枢巨砧机甲 (`SilicantAnvilWalker`)**, **☠ 裂隙骨卫 (`InverseBoneGuard`)** — with compact strength pips.
    - **Fortification & Heavy Weapon Symbols**: Blast-door lock bars on cell borders + inside-cell turret / heavy corridor cannon / vent-valve icons color-coded by live state (`active` emerald/amber, `unpowered` slate-gray lightning-slash, `damaged` orange, `destroyed` crossed-out red).
    - **Mission Plan & Action Bar**: Compact top mission selector (`夺舰 / 特种破袭 / 装药毁舰 / 牵制拖延`), intel status pill (`情报覆盖 64% · 间谍渗透`), 1-click **`🚀 呼叫外舰增援`** with pre-computed Rust ETA & PD risk `%`, and 3 emergency buttons (`抽真空 / 锁深核 / 自毁引信`), with detailed battle logs folded inside `<details class="v2-fold">`.

