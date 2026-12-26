# Merged Design v1: Unified Multi-Deck Boarding Warfare with Live External Reinforcements, Mandatory Ground Conquest & Four-Faction Asymmetric Wild Invasions

> **Synthesis Provenance**: Synthesized from blind Stage 1 drafts [01_draft_party_a.md](01_draft_party_a.md) (Host Agent) and [01_draft_codex.md](01_draft_codex.md) (Codex `gpt-6.3-astra`). This v1 specification resolves all cross-party divergences into one internally consistent pure-integer architecture and proceeds directly to Wave 2 blind adversarial red-team review (`effort=high`).

---

## 1. Cross-Party Comparison Matrix (Convergence vs. Divergence)

| Design Dimension | Party A (`01_draft_party_a.md`) | Codex (`01_draft_codex.md`) | Merged v1 Resolution & Attribution |
|---|---|---|---|
| **Core Unifying Thesis** | 3-tier warfare loop: giant ships as mobile castles (frequent boarding + external relief), planets as fortresses (mandatory ground conquest), wild factions as asymmetric ecological pressures | Armed projection personnel as the single scarce strategic currency linking naval boarding, planetary conquest, and wild crises | **Converged & Combined**: Adopt Codex's unifying personnel-scarcity thesis + Party A's 3D multi-deck mobile-castle gameplay loop |
| **Boarding Trigger Frequency** | Shield=0 OR exposed `FaceId` breach OR `hp <= 85%` OR hangar/dock-rack Force-Entry | Existing triggers + local PD suppression + **3-day low-yield gunfire stall (`< 2% HP/day`)** + integer AI utility equation | **Combined**: Adopt ALL triggers (Shield=0 / `FaceId` breach / `<= 85%` HP / 3-day `< 2% HP/day` armor-stall / dedicated hangar Force-Entry) + Codex's AI utility `U` |
| **Boarding Internal/External Doctrines** | Explicit 4 enums (`ExtOffense`, `IntOffense`, `ExtDefense`, `IntDefense`) + 4 emergency actions (`vent_frontline`, `seal_core`, `counter_sortie`, `scuttle_charge`) | Fleet-level doctrine (`SetBoardingDoctrine`) + `RequestBoardingSupport` / `DispatchBoardingWave` / `BoardingEmergency` (allies dispatch under own authority) | **Combined**: Adopt Party A's exact 4-doctrine enum matrix & 4 emergency actions + Codex's explicit authority split (`RequestBoardingSupport` signal + `DispatchBoardingWave` command so allies never silently conscript each other) |
| **External Reinforcement Anti-Exploit Math** | Per-ship daily shuttle throughput + outer PD loss formula | Shared PD budget split across concurrent waves + **persistent integer remainder** `(N * loss_bp + rem) / 10_000` preventing micro-wave rounding exploits | **Adopt Codex's math** + Party A's concrete hangar/dock-rack/lifeboat daily throughput capacities |
| **3D Topology & Runtime Cost** | Read 3D `MultiDeckLayout` + `ServiceTrunk` vertical speed `1.35x` vs drill `0.65x` | Blueprint-cached `BoardingGraph` + **`u64` 60-cell / `u128` 94-face bitsets** (zero daily heap allocs) | **Combined**: Adopt Codex's cached `BoardingGraph` + `u64`/`u128` bitsets + Party A's `ServiceTrunk` cross-deck rate |
| **Natural-Person Conservation Layer** | `camp.attacker_cohorts` + single exit `conclude_boarding_campaign` | Unified `force_transfer.rs` (`ForceLot` with unique `LotId` & reserve/commit version check) covering BOTH boarding AND planetary landings | **Adopt Codex's `force_transfer.rs` `ForceLot` ledger** + Party A's single exit `conclude_boarding_campaign` & prisoner/evacuation closure |
| **Boarding Victory & Stalemate Cap** | Citadel OR `>= 65%` cells + engines; tier cap `12/20/30/45d` + Day-15 escalation | Hold Citadel + primary power/engine **3 consecutive days** (with blueprint fallback); reinforcements don't reset cap; 15d stall retreat check; 60d hard cap | **Combined**: 3-day hold of Citadel + Engine/Power (or `>= 70%` cells + defender armed = 0) + tier hard cap (`Small 15d / Medium 25d / Capital 35d / Titan 50d`, non-resetting) + Day-15 escalation |
| **System & Planet Occupation** | Add `sys.orbital_control_by`; empty systems auto-occupy, operational systems require ground conquest; optional legacy rule toggle | Delete direct `sys.occupied_by` writes in `military.rs` & `ground_warfare.rs`; centralize into single **`occupation.rs::derive_occupation`** + deduplicated war-score keys + fix `control_power > 0` ground bug | **Adopt Codex's `occupation.rs` single-source derivation + war-score dedup + `control_power > 0` fix** + Party A's `orbital_control_by` + orbital bombardment siege attenuation |
| **AI Planetary Landing Orchestration** | Daily launch when orbital control held + monthly troop embarkation + emergency naval-crew landing fallback | Persistent `InvasionTask` state machine (`Recruit→Assemble→Embark→Escort→Suppress→Land→Sustain→Garrison→Release`) with fleet lock + event-driven advance | **Adopt Codex's persistent `InvasionTask` state machine** + Party A's emergency surplus-naval-crew fallback (at 65% combat effectiveness) & 180d blockade attrition so wars never deadlock |
| **Wild Planet Occupation & Human Pop Safety** | `pl.wild_occupation_by: Option<PolityId>` preserves `PlanetPopPool` intact (0 human cohort drift), routes ecological income to wild occupier | Inversewake uprising human turncoats transferred from local pop vs non-human vanguard; Starweave strict `free+committed+lost == initial` | **Adopt Party A's `pl.wild_occupation_by`** (0 human cohort drift!) + keep Inversewake surface uprising units strictly non-human Rift cult/vanguard (zero cross-species pop-pool contamination!) + adopt Codex's strict Starweave soul-conservation invariant |
| **Multi-Crisis Pacing & Void Swarm** | Max 1 active wild `ActiveInvasion` at a time, paused during Swarm `BroodInvasion`, hard planet caps | `crisis_budget.rs` (`Staggered | Concurrent | Sandbox`), **default max 2 active crisis fronts** (Swarm takes 1 slot during `BroodInvasion`, leaving 1 slot for wild crises), **never force-peace ongoing wild wars on Swarm wake**, **Y045 last-colony survival guard** | **Adopt Codex's 2-slot `crisis_budget.rs` + no forced peace + Y045 last-colony guard** + Party A's per-faction held-planet caps (`Ironfang <= 8`, `Inversewake <= 5`, `Silicant <= 4`, `Starweave = 0`) |
| **Implementation Phase Order** | Phase 1 Boarding → Phase 2 Ground → Phase 3 Wild | **Phase 1 Ground Conquest FIRST → Phase 2 3D Boarding + External Reinforcements → Phase 3 Wild Invasions** | **Adopt Codex's Phase Order** (fixing ground conquest first establishes the real strategic trade-off between landing troops vs boarding reinforcements!) |

---

## 2. Unified Architecture & Module Contracts

### 2.1 High-Level Daily Control Flow (0-Lua, Strict Incremental Budget `<= 0.897 ms/day` avg)

```text
  Player / AI Sovereign / Wild Expedition Director
                        │
                        ▼ SeatCommand (validate -> reserve -> commit)
  ┌─────────────────────────────────────────────────────────────────────┐
  │ 1. military.rs (Rayon par_iter -> sorted commit)                    │
  │    - Fleet transit arrival -> updates per-system live fleet index   │
  │    - Naval combat -> shield=0, FaceId surface/PD breaches, 3d stall │
  │    - Friendly-fire auto-suppression on active friendly boardings    │
  │    - Starbase destruction -> sets orbital_control_by (NOT occupied) │
  │    - Emits compact DayWarEvents (arrivals, breaches, starbase_fall) │
  ├─────────────────────────────────────────────────────────────────────┤
  │ 2. force_transfer.rs (Unified Transaction Layer, 0 Drift)           │
  │    - ForceLot { lot_id, origin_planet, role, unit_kind, heads,      │
  │                 owner_polity, state: Ship|Transit|Boarding|Surface }│
  │    - plan_transfer() -> reserve(version) -> commit_transfer()       │
  ├─────────────────────────────────────────────────────────────────────┤
  │ 3. boarding_combat.rs  <── ship/boarding_graph.rs (cached u64/u128) │
  │    - Active campaign index ONLY (O(active_boardings), 0 idle cost)  │
  │    - Resolve external reinforcement waves (shared PD + remainder)   │
  │    - Resolve 3D multi-deck corridor combat via resolve_front_round  │
  │    - Single exit: conclude_boarding_campaign() (Capture/Repel/Sink) │
  ├─────────────────────────────────────────────────────────────────────┤
  │ 4. ground_warfare.rs  +  occupation.rs (Single Derivation Point)    │
  │    - Orbital blockade & limited bombardment (underground -75% dmg)  │
  │    - Surface combat via resolve_front_round (require control_pow>0) │
  │    - Recompute derive_occupation(sys_id) ONLY on dirty systems      │
  │    - Deduplicated war_score ledger (war_id, target_id, event_kind)  │
  ├─────────────────────────────────────────────────────────────────────┤
  │ 5. wild_factions.rs  <── crisis_budget.rs  <── void_swarm.rs        │
  │    - 4 asymmetric invasion engines + ecological stock & upkeep      │
  │    - CrisisDirector allocates max 2 major crisis fronts (Lua mode)  │
  │    - Wild factions participate in 3D boarding & planetary landings  │
  ├─────────────────────────────────────────────────────────────────────┤
  │ 6. ai.rs (Event-Driven Daily React + Rayon Monthly Planner)         │
  │    - Consumes DayWarEvents for immediate boarding, reinforcement,   │
  │      and InvasionTask handoffs (zero daily whole-galaxy BFS)        │
  └─────────────────────────────────────────────────────────────────────┘
                        │
                        ▼ SeatView + diff_seat_views -> sc-cli & Web UI
```

### 2.2 New & Modified Files (Exact Module Boundaries)

| Module | Path | Responsibility |
|---|---|---|
| **Cached 3D Boarding Graph** | `crates/sc-core/src/v2/ship/boarding_graph.rs` *(new)* | Build & cache blueprint-versioned 3D `BoardingGraph` from `MultiDeckLayout` (`6/18/36/60` cells -> `u64` masks, `22/42/66/94` exposed `FaceId`s -> `u128` masks, horizontal edges, vertical shaft edges via `ServiceTrunk` vs bulkhead drill edges, `enclosed_core` entry lock, `LegacyTopologyV1` adapter). |
| **Unified Force Transfer Ledger** | `crates/sc-core/src/v2/force_transfer.rs` *(new)* | `ForceLot`, `TransferRequest`, `TransferPlan`, `TransferReceipt`; atomic reserve/commit preventing double-booking across boarding & landings; reconciles 100% with `PlanetPopPool` and `ship_cohorts.rs` (`verify_force_lot_conservation`). |
| **Single-Source Occupation Engine** | `crates/sc-core/src/v2/occupation.rs` *(new)* | `derive_occupation(world, sys_id) -> OccupationDecision`; manages `StarSystemV2.orbital_control_by`, `PlanetV2.wild_occupation_by`, `PlanetGroundForces.surface_controller`, `StarSystemV2.occupied_by`, and deduplicated `award_unique_war_score`. |
| **Crisis Budget Director** | `crates/sc-core/src/v2/crisis_budget.rs` *(new)* | `CrisisMode` (`Staggered | Concurrent | Sandbox`), active 2-front crisis slot budget coordinating `void_swarm.rs` and all 4 `wild_factions.rs` actors, Y045 last-colony survival guard. |
| **Multi-Deck Boarding Engine** | `crates/sc-core/src/v2/boarding_combat.rs` *(upgrade)* | 4-doctrine internal/external offense & defense, multi-wave external ship reinforcements (attack & defense), shared PD screen + remainder math, tactical depressurization, 3-day citadel/engine hold, single exit `conclude_boarding_campaign`, AI utility & wild-faction boarding enabled. |
| **Ground Warfare & Invasion Tasks** | `crates/sc-core/src/v2/ground_warfare.rs` *(upgrade)* | Fix `control_power > 0` occupation gate; add orbital blockade attrition & limited bombardment; add persistent `InvasionTask` AI state machine (`Recruit..Release`) for human wars & wild enclave crusades; support wild faction planetary landings & Inversewake surface uprisings. |
| **Wild Deep-Space Invasions** | `crates/sc-core/src/v2/wild_factions.rs` *(upgrade)* | Replace hard `6–10` ship caps with ecological stock/upkeep budgets; implement 4 asymmetric invasion arcs (`SporeWaaagh`, `RiftIncursion`, `RelicCrusade`, `ProphecyStrike`), wild ship capture/scrap handling, `wild_occupation_by` ecological harvesting, relic tribute diplomacy. |
| **Naval Combat Hook** | `crates/sc-core/src/v2/military.rs` *(modify)* | Remove direct `sys.occupied_by = Some(...)` at L4251; emit `DayWarEvents` (`StarbaseFall`, `LowYieldGunfireStall`, `FleetArrived`, `HullBreach`); auto-suppress friendly gunfire against actively boarded hulls; enforce `conclude_boarding_campaign(ShipDestroyed)` before ship removal. |
| **Commands, Rules & Projection** | `types.rs`, `engine.rs`, `projection.rs`, `sc-script/src/v2.rs`, `v2_rules.lua`, `v2_ai.lua`, `sc-cli/src/render.rs` | Wire new `SeatCommand`s, `#[serde(default)]` Lua configs, dirty-section `SeatView` diffing, and CLI rendering. |
| **Visual-First UI** | `web/js/ship_deck_svg.js`, `web/js/ship_cutaway_tabs_ui.js`, `web/js/ground_wild_ui.js`, `web/js/galaxy_v2_map.js` | Render 3D multi-deck boarding breaches, deck control tints, depressurized cells, incoming reinforcement wave arrows, 1-click "Call External Ship Relief" & emergency buttons, orbital-vs-occupied system badges, and 4-faction invasion banners (zero JS gameplay math, `morphHtml`). |

### 2.3 Authoritative `SeatCommand` Extensions (Single Schema Registry)

Retain `LaunchMarineBoardingAssault` and `LaunchPlanetaryInvasion` for backward compatibility, and add 6 focused commands:

| `SeatCommand` Variant | Seat | Key Fields | Authority & Validation |
|---|---|---|---|
| `SetShipBoardingDoctrine` | `Lord` | `fleet_id: Option<FleetId>`, `ship_id: Option<ShipId>`, `ext_offense`, `int_offense`, `ext_defense`, `int_defense` | Validates ownership & non-house guard; applies to target ship or all owned ships in fleet. |
| `RequestBoardingSupport` | `Lord` | `target_ship_id`, `side: BoardingSide`, `desired_heads: i64`, `expiry_day: u64` | Publishes an allied support distress beacon on the active campaign (NEVER auto-conscripts allied ships; allies respond via `DispatchBoardingWave`). |
| `DispatchBoardingWave` | `Lord` | `target_ship_id`, `source_fleet_id`, `source_ship_id: Option<ShipId>`, `side: BoardingSide`, `unit_kind: Option<String>`, `heads: i64`, `entry_face: Option<u8>` | Caller must own `source_fleet_id` (same system, `travel_days_left == 0`), diplomatic alignment must match `side` (war enemy of defender for `Attack`; owner or war ally/TradePact defender for `Defend`), reserves `ForceLot` atomically against daily launch & entry-face throughput caps. |
| `TriggerBoardingEmergency` | `Lord` | `target_ship_id`, `action: BoardingEmergencyAction` (`VentFrontline`, `SealCore`, `CounterSortie`, `ScuttleCharge`), `deck_z: Option<i8>` | Defender-only on active boarding; cooldowns & explicit civilian/hull costs enforced in Rust. |
| `SetOrbitalOperation` | `Lord` | `system_id`, `stance: OrbitalStance` (`BlockadeOnly`, `SelectiveBombard`, `HeavySiege`, `SupportLanding`) | Requires `orbital_control_by == Some(polity_id)`; tunes fort suppression vs collateral stability/pop cost. |
| `NegotiateWildTribute` | `Lord` | `faction_id`, `offer_kind` (`IronfangRedirect`, `SilicantRelicTribute`, `StarweaveSafePassage`) | Extends existing `InteractWildFaction` / explicit peace-buyout during `RelicCrusade` & `SporeWaaagh` strictly via existing funded `Polity -> Households` ledger transfers (0 `External` flow). |

*(Note: AI amphibious task allocation `InvasionTask` is an internal AI planner state inside `WorldV2.governance.ground_warfare.ai_invasion_tasks`, executing exclusively through standard `RecruitGroundUnits`, `EmbarkGroundForces`, `MoveFleet`, `SetOrbitalOperation`, and `LaunchPlanetaryInvasion` commands so players and AI share 100% identical authoritative rules!)*

---

## 3. Core Algorithms, Data Structures & Correctness Invariants

### 3.1 Section A — Frequent 3D Multi-Deck Boarding & Live External Ship Reinforcements

#### A1. Broadened Boarding Trigger Envelope (Making Boarding Frequent on Giant Ships)
`check_target_boarding_window(world, target_ship_id, attacker_fleet_id)` returns `Some(BoardingWindowReason)` if ANY condition holds:
1. **Shield Down**: `deck_runtime.shield_hp_milli == 0` (after 1–2 naval salvos on a brawling ship);
2. **Surface Breach**: Any exposed `FaceId` has `surface_hp_bp < 5_000` (or legacy `airlock_breached_for_boarding`);
3. **Hull Wear**: `hp_milli * 10_000 <= max_hp_milli * 8_500` (`<= 85% HP`);
4. **Gunfire Armor-Stall (Codex)**: Target ship has survived `>= 3` consecutive combat days in the current engagement while taking `< 200 bp` (`< 2% max_hp`) net hull damage per day (classic armor-ricochet stalemate -> boarding becomes the decisive solution!);
5. **Mobility / Crew / PD Compromise**: `immobilized_for_boarding`, fuel `<= 15%`, `crew_assigned < crew_min` (ONLY for `uses_human_population == true` hulls — non-human wild hulls are immune to human crew-deficit checks!), or 0 surviving `PointDefenseArray` mounts;
6. **Dedicated Force-Entry**: Attacker fleet carries `>= 1` intact `AssaultShuttleHangar` or `ExternalCraftDockRack` (or belongs to a boarding-specialist wild faction: `Ironfang`, `Starweave`, `Inversewake`), allowing forced breach even against an intact hull at full outer-PD interception risk.

AI tactical eligibility uses `faction_combat_capabilities(pid).can_board && faction_combat_capabilities(def_pid).can_be_boarded` (NO longer skipping wild factions!) and evaluates the pure-integer utility score:
$$U = \frac{P_{\text{cap}} \cdot V_{\text{prize}}}{10000} + V_{\text{firepower\_suppressed}} - L_{\text{exp}} \cdot C_{\text{unit}} - W_{\text{divert}} \cdot H_{\text{commit}}$$
where $P_{\text{cap}}$ scales up when gunfire is stalled or target engines/PD are damaged, and $W_{\text{divert}}$ is higher if the fleet is currently locked to an urgent `InvasionTask` (creating real strategic tension between capturing a Titan vs invading a planet!).

#### A2. Blueprint-Cached 3D `BoardingGraph` (Zero Daily Heap Allocation)
- Keyed by `(blueprint_id, layout_version)` (with `LegacyTopologyV1` adapter for legacy ships):
  - Nodes: `cell_id: u8` (`0..60`), represented at runtime by `u64` bitmasks (`seized_mask`, `contested_mask`, `depressurized_mask`, `sealed_mask`, `entry_mask`, `citadel_mask`, `power_engine_mask`).
  - Exposed faces: `face_id: u8` (`0..94`), represented by `u128` bitmasks (`breached_faces_mask`, `friendly_airlock_faces_mask`).
  - **Enclosed core lock**: Cells with `is_enclosed_core == true` (`2` on Capital, `6` on Titan) have **0** `FaceId` mappings and can NEVER be entered directly from external waves; attackers must fight through outer/adjacent decks first!
  - Horizontal adjacency: orthogonal cells on the same `deck_z`.
  - Vertical adjacency (`±z`):
    - Connected via a `ServiceTrunk` cell -> transit rate multiplier `13_500 bp` (`1.35x`);
    - Connected through solid inter-deck bulkhead (no `ServiceTrunk`) -> plasma-breach crawl rate `6_500 bp` (`0.65x`), requiring either `BreachAssault` / `GenePaladin` / `TunnelSapper` / Wild shock units or `+2` days breach delay.

#### A3. External Offense/Defense & Live Multi-Ship Reinforcement Waves
- **Campaign State**: One `ShipBoardingCampaign` per targeted ship, holding:
  - `attacker_doctrines: (BoardingExternalOffense, BoardingInternalOffense)` & `defender_doctrines: (BoardingExternalDefense, BoardingInternalDefense)` (defaulting from ship/fleet doctrines, switchable live via `SetShipBoardingDoctrine`);
  - `pending_waves: Vec<BoardingWaveTransit>` (1-day insertion transit, storing `lot_id`, `side`, `source_ship_id`, `entry_face`, `heads`);
  - `attacker_lots: Vec<LotId>` (real embarked attackers currently inside the target ship — independent of whether the launching carrier later retreats or sinks!);
  - `active_support_requests: Vec<BoardingSupportRequest>` (distress beacons visible to allied polities & AI relief fleets);
  - `pd_remainder_att: u32`, `pd_remainder_def: u32` (persistent cross-wave integer casualty remainders — Codex anti-exploit);
  - `hold_objectives_days: u8` (must reach `3` consecutive days holding objectives), `stall_days: u8`, `max_duration_days: u16` (`Small: 15`, `Medium: 25`, `Capital: 35`, `Titan: 50` — NEVER extended by reinforcements!).
- **Live External Reinforcements (Same-System Friendly/Allied Ships — Including Mid-Battle Arrivals!)**:
  - After `military::step_military_day` moves fleets, any friendly or allied fleet now present in `camp.system_id` with `travel_days_left == 0` can immediately execute `DispatchBoardingWave` on THAT SAME DAY!
  - **Per-Source Daily Launch Throughput**: Each source ship has a shared daily launch budget:
    $$\text{LaunchCap}(s) = 2500 \cdot N_{\text{hangar}} + 1200 \cdot N_{\text{dock\_rack}} + 400 \cdot \mathbb{I}[\text{intact\_hull}]$$
  - **Per-Entry-Face Daily Docking Throughput**: Each open breach/airlock `FaceId` admits at most `3_000` heads/day (preventing instant 50,000-troop teleportation through one airlock).
  - **Defender Relief Docking**: Friendly external ships dock into `friendly_airlock_faces_mask` (exposed faces on cells NOT seized by attacker and NOT depressurized). If all friendly faces are contested/seized, defenders may still execute a **Reverse Counter-Breach** through a contested face at `+1_500 bp` interception penalty!
  - **Shared Outer PD Interception (Exact Anti-Split Integer Math)**:
    - Collect total surviving enemy PD screen `D_total` covering incoming waves for side `S` (target ship's surviving `PointDefenseArray`/`ReconPdPod` modified by `BoardingExternalDefense`, PLUS allied escort ships in system under `EscortIntercept` for `Attack` waves; attacker blockade fleet outer PD for `Defend` relief waves).
    - Split `D_total` proportionally across all concurrent incoming waves `w` of side `S` that day: $D_w = \lfloor D_{\text{total}} \cdot N_w / \sum N \rfloor$ (so PD firepower is NEVER duplicated across multiple simultaneous waves!).
    - For wave `w` of size $N_w$ with shuttle armor/suppression $E_w$:
      $$\text{loss\_bp}_w = \text{clamp}\left(\left\lfloor \frac{10000 \cdot D_w}{\max(1, D_w + E_w)} \right\rfloor, \; 200, \; 4800\right)$$
      $$\text{dead}_w = \left\lfloor \frac{N_w \cdot \text{loss\_bp}_w + \text{rem}_S}{10000} \right\rfloor, \quad \text{rem}_S \leftarrow (N_w \cdot \text{loss\_bp}_w + \text{rem}_S) \bmod 10000$$
    - Immediately commit `dead_w` through `force_transfer::apply_lot_casualties` (`0 persons` drift), and deliver `N_w - dead_w` into `camp.attacker_lots` (attack) or target ship `ship_ground_slices` / `ship_cohorts` (defense)!
- **Friendly-Fire Auto-Suppression in `military.rs`**:
  - While `world.assets.active_boardings.contains_key(ship_id)`, ships belonging to `camp.attacker_polity` (or its war allies) firing on `ship_id` automatically switch to **Suppression Mode**: hull damage scaled to `15%` (preventing accidental destruction of your own boarders & prize ship), while applying `2.0x` suppression damage against surviving external `PointDefenseArray` and `EngineRoom` faces! (Hostile third parties and Void Swarm still fire at 100% lethal hull damage.)

#### A4. Internal Multi-Deck Resolution, Emergency Actions & Deterministic Termination
- **Frontline Allocation**: Each contested cell `c` gets a deterministic share of surviving attackers (`camp.attacker_lots`, filtered to `corridor_deployable == true`) vs defenders (target ship `Marine` / `ship_ground_slices` + armed `NavalCrew` at 40% combat weight; non-human wild ship garrison for wild hulls), guaranteeing every combatant fights in at most ONE cell per day!
- **Battle Kernel**: Reuses `ground_warfare::resolve_front_round(PlanetaryTheater::ShipboardCorridor, vacuum_toxic = cell_is_depressurized, ...)` with doctrine modifiers:
  - `BulkheadChokepoint`: intact bulkhead cells defender defense `+30%`, advance rate `-20%`;
  - `SpearheadCitadel`: shortest-path cells toward `citadel_mask` attacker offense `+18%`, attacker casualties `+15%`;
  - `EngineSabotage`: seizing any `EngineRoom` / `EnergyPool` cell immediately forces `thrust_scale_bp = 0` (preventing target ship escape!) and drops defender weapon/PD power gear;
  - `TacticalDepressurize` / `TriggerBoardingEmergency::VentFrontline`: marks up to 3 contested non-core cells in `depressurized_mask` for `4` days (cooldown `8` days); forces `vacuum_toxic = true` in `resolve_front_round` (unsealed troops suffer `-45%` combat effectiveness + `6%/day` suffocation casualties; `VoidRanger`, `GenePaladin`, `Silicant*` are 100% immune!), applies collateral civilian casualties in any vented `CivilianHabitatCity` (`+120 bp` war fatigue), and temporarily disables vented workshop/bay production until repressurized;
  - `TriggerBoardingEmergency::SealCore`: locks bulkheads around `citadel_mask` & `enclosed_core` (`+45%` defense for `3` days, cooldown `10` days, blocks defender counter-sortie out of core);
  - `TriggerBoardingEmergency::CounterSortie`: commits `HeavyMarineBarracks` garrison + recently docked relief troops for `+25%` defender attack (`3` days) to push back `cell_progress_bp` on contested cells;
  - `TriggerBoardingEmergency::ScuttleCharge`: only usable when attacker holds `>= 50%` cells or `hold_objectives_days >= 1`; after a `2`-day fuse (giving attackers 2 days to seize `CitadelBridge` and disarm it!), detonates the ship cleanly via `conclude_boarding_campaign(Scuttled)` rather than surrendering a Titan intact!
- **Cell Progress & Victory**:
  - `delta_p = clamp(K * (A_i - D_i) / max(1, A_i + D_i), -K, K)`; strictly requires `alive_attackers > 0` for `delta_p > 0`;
  - From Day 15 onward, both sides take `+8%/day` decisive-escalation intensity (capped at `2.5x`) so battles converge crisply;
  - **Capture Victory**: Attacker holds `citadel_mask` AND at least 1 primary `power_engine_mask` cell (or `>= 70%` of all cells when blueprint lacks standard bridge/engine) for `3` consecutive days, OR defender armed force reaches `0` while attacker holds `>= 1` objective;
  - **Defender Repel Victory**: All `attacker_lots` eliminated/captured, OR defender recaptures all `entry_mask` cells and eliminates isolated pocket;
  - **Hard Cap (`15/25/35/50d`) or `15d` Stall**: Forces orderly evacuation of surviving `attacker_lots` to any friendly ship in system (or surrender into `Prisoner` custody if no friendly ship remains in system).
- **Single Exit Function `conclude_boarding_campaign(world, target_ship_id, outcome)`**:
  - **MUST** be called on EVERY exit path (Capture, Repel, Peace Treaty, Ship Destroyed/Scuttled, Escape into Warp)!
  - On **Human Captures Human**: `attacker_lots` convert directly into ship `Marine` cohorts/slices; surviving enemy crew/civilians convert to `Prisoner` cohorts (existing ransom/repatriation flow, `0` person drift).
  - On **Wild Captures Human**: Surviving human crew/civilians evacuate to friendly ships in system if present, else enter explicit `world.assets.wild_prisoner_custody` linked to the captured hull (repatriated when humans recapture/destroy the hull or via rescue — NEVER dropped from `PlanetPopPool` and NEVER converted into non-human crew!). Captured hull is refitted as a Wild Warhulk (`owner = OwnerId::Polity(wild_pid)`, `crew_assigned = 0`).
  - On **Human Captures Wild**: Non-human defenders destroyed; `attacker_lots` take over hull (human prize salvage/reverse-engineering bonus!).
  - On **Ship Destroyed/Scuttled**: Target ship cohorts + `attacker_lots` + any `pending_waves` already docked are atomically retired via `force_transfer::retire_destroyed_lots` (in-transit waves return to source ship if alive, else retired). **Zero `OriginCohort` drift guaranteed!**

### 3.2 Section B — Unified `ForceLot` Transaction Layer (`force_transfer.rs`)

```rust
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ForceLotLocation {
    PlanetGarrison { planet_id: PlanetId },
    ShipEmbarked { ship_id: ShipId },
    BoardingTransit { target_ship_id: ShipId, source_ship_id: ShipId, arrival_day: u64 },
    BoardingInterior { target_ship_id: ShipId, side: BoardingSide },
    PlanetaryLanding { planet_id: PlanetId, campaign_attacker: PolityId },
    PrisonerCustody { holder_ship_id: Option<ShipId>, holder_polity: PolityId },
}
```
- **Accounting Invariant (Checked in Tests & Monthly Verification)**:
  - For every human `(origin_planet, pool)`:
    - `PlanetGarrison` + `PlanetaryLanding` lots reconcile 100% with `PlanetPopPool.standing_army_persons` (or `deployed_ground_persons`);
    - `ShipEmbarked` + `BoardingTransit` + `BoardingInterior` + `PrisonerCustody` lots reconcile 100% with `PlanetPopPool.assigned_ship_persons` (atomic accounting transfer `assigned_ship_persons <-> deployed_ground_persons` on landing/evacuation);
    - `reserve_lot(lot_id, expected_version, heads)` prevents any troop slice from being double-booked to both a boarding wave and a planetary invasion in the same tick!

### 3.3 Section C — Mandatory Ground Conquest (`occupation.rs`) & Persistent AI `InvasionTask`

1. **Single Authoritative Derivation (`derive_occupation(world, sys_id)`)**:
   - Remove direct `sys.occupied_by = Some(...)` writes from `military.rs:4251` and `ground_warfare.rs:2328`.
   - Define `P(s)` = set of planets in system `s` that are `ColonizationStage::Operational` owned by a hostile polity OR active unpurged Wild Faction enclaves.
   - Rule:
     - If `P(s)` is empty (`P(s) == ∅`): `starbase_hp == 0 && orbital_control_by == Some(att)` immediately derives `sys.occupied_by = Some(att)` (preserves fast outpost/mining frontier wars & existing uninhabited-system tests).
     - If `P(s)` is non-empty (`P(s) != ∅`):
       - Destroying starbase sets `sys.orbital_control_by = Some(att)` ONLY (grants deduplicated `500 bp` orbital-control war score, cuts enemy starport supply/trade, unlocks `SetOrbitalOperation`).
       - `sys.occupied_by` becomes `Some(att)` **IF AND ONLY IF** `sys.orbital_control_by == Some(att)` **AND** every planet `p ∈ P(s)` has `surface_controller == Some(att)` (or `wild_occupation_by == Some(att)` for wild invaders).
       - Peace treaty annexation (`WarGoal::Annex`): Only systems with `sys.occupied_by == Some(att)` qualify for full system annexation; partially conquered multi-planet systems retain per-planet `surface_controller` war-score bonuses (`+800 bp` per conquered planet, deduplicated by `(war_id, planet_id, "planet_capture")`) without allowing bloodless naval annexation!
2. **Ground Combat Bug Fix + Siege Mechanics**:
   - Fix `ground_warfare.rs:2287`: `occupation_progress_bp` ONLY advances when `alive_attacker_heads > 0 && outcome.attacker_control_power > 0`!
   - **Orbital Blockade & Bombardment**: While `sys.orbital_control_by == Some(att)` with a friendly fleet in orbit:
     - Every `30` days of continuous blockade lowers enemy garrison supply/morale (after `180` days, garrison effectiveness decays by `-35%`, preventing unbreakable turtling);
     - `SelectiveBombard` / `HeavySiege` reduces `fort_level` progress daily (`SubterraneanVaults` resists `75%` of orbital bombardment, rewarding `TunnelSapper` + `BreachAssault` ground armies!).
3. **Persistent Event-Driven AI `InvasionTask` State Machine**:
   - Stored in `world.governance.ground_warfare.ai_invasion_tasks: BTreeMap<PolityId, Vec<InvasionTask>>` (max `2` active tasks per polity: 1 war front + 1 wild-enclave crusade/liberation):
     ```text
     Recruit -> Assemble -> Embark -> Transit -> SuppressOrbit -> Land -> Sustain -> Garrison -> Release
     ```
   - **Monthly Planner**: Selects highest-priority enemy planet (or hostile Wild Enclave / occupied colony to liberate), computes theater-counter unit mix (checking `vacuum_toxic` -> `VoidRanger`/`GenePaladin`, `SubterraneanVaults` -> `TunnelSapper`, `OpenPlains` -> `HeavyArmor`+`Artillery`, `Inversewake` -> `GenePaladin`), queues missing units, assigns a transport/battle fleet (`task_locked = true` so `ai::react_daily` won't wander off after killing the starbase!).
   - **Event-Driven Daily Advance (`O(active_tasks)`)**: Consumes `DayWarEvents` (`FleetArrived`, `StarbaseFall`, `InvasionComplete`):
     - The exact day `StarbaseFall` sets `orbital_control_by == Some(pid)` (or the task fleet arrives in an already-controlled orbit), the locked fleet immediately launches `LaunchPlanetaryInvasion`!
     - **Anti-Deadlock Fallback**: If a war fleet wins `orbital_control_by` on a weakly defended planet (`garrison <= 1_500`) and carries no dedicated Marines yet, it may deploy surplus `NavalCrew` above `crew_min` as emergency naval landing parties (at `65%` combat effectiveness). If two consecutive landing attempts fail or `180d` timeout expires, task transitions to `Release` and AI either rallies more troops or considers limited/white peace.

### 3.4 Section D — Four-Faction Asymmetric Wild Invasions & `CrisisDirector`

#### D1. Replacing Fixed `6–10` Ship Caps with Ecological Fleet & Army Budgets
All 4 Wild Factions wake at **Year 3** (`WILD_WAKE_MONTH = 36`, preserving Day-0 genesis & starter tutorials), and open full expedition eligibility at **Year 8** (`month >= 96`, Lua-configurable):

| Wild Faction | Core Asymmetric Loop & Invasion Trigger | Fleet & Army Budget | Planetary & Boarding Behavior | Counterplay & Collapse Condition |
|---|---|---|---|---|
| **铁牙孢子战帮 (`ironfang_holds`)** | **Spore-Scrap Waaagh (`SporeWaaagh`)**: Salvages battle wrecks + raids -> `ecological_stock >= 2_200` & `momentum_bp >= 5_000` (or guarantee window Y12–Y24) ignites multi-fleet Crusade | Dynamic cap `12 + 3 * held_planets` (hard ceiling `32` ships); each ship & spore landing wave deducts real `ecological_stock` | **High-frequency ramming/boarding** to capture human warships as Scrap Warhulks; launches real **Spore-Pod planetary landings** (`IronfangMob + SlagLobber + Juggernaut`); conquered worlds get `wild_occupation_by = Some(ironfang)` (`<= 8` worlds max) yielding `+180 scrap/mo` | Idle infighting `-8%/mo`; 6 months without a major win triggers **Tribal Splinter** (`-12%/mo` stock + momentum crash); Redirect Tribute; Armor+Artillery liberation & Enclave ground purge |
| **裂隙熵蚀战团 (`inversewake_covenant`)** | **Rift Uprising & Crusade (`RiftIncursion`)**: Corrupts turbulent human worlds (`happiness < 45%` or `stability < 48%`); when any world hits `corruption_bp >= 7_500`, ignites a **real domestic surface uprising campaign** (`InverseHushZealot + RiftStalker + BoneGuard`) AND opens a Rift Crusade when galactic corruption/entropy peaks (window Y20–Y36) | Dynamic cap `10 + 3 * held_planets` (hard ceiling `24` ships) funded by harvested `rift_entropy_charge` | High-EW ambush fleets + **fear-aura shipboard boarding** (`-25%` morale to non-immune human crews); seizes corrupted worlds (`<= 5` max, `wild_occupation_by`) feeding `+150 entropy/mo` | **GenePaladin** (`entropy_immune = true`) hard-counters both Rift boarding & surface uprisings; `PurgeRiftCorruption` (`180d` immunity shield); ground liberation & Enclave purge |
| **硅枢铸炉修会 (`silicant_concord`)** | **Relic Reclamation Crusade (`RelicCrusade`)**: Peaceful tech-trader early on; triggers when any human MegaCorp reaches **`Gen.4+`** frontier OR a polity hoards `>= 3` high-mineral/volcanic worlds without an active Relic Forge pact (window Y28–Y42 or post-Swarm Y62–Y85) | Dynamic cap `10 + 2 * held_planets` (hard ceiling `20` ships) funded by enclave/occupied `forge_ore_stock` | Heavy armor + thermal beams + **blueprint-extraction boarding**; **vacuum/volcanic-immune cyber-walker landings** (`CyberGuard + AnvilWalker + SearAdept`) seizing mineral/volcanic worlds (`<= 4` max) | Dual counterplay: sign **`SilicantRelicTribute`** peace-pact (pay credits/ore tribute -> instant truce + joint R&D boost) OR crush with VoidRangers/HeavyArmor and purge Forge Enclave for huge material/FoM spoils |
| **织星古舟遗裔 (`starweave_court`)** | **Prophecy Decapitation Strike (`ProphecyStrike`)**: Strictly finite `ark_souls` (`free + committed + lost == 18_000`, zero growth!); triggers when any human empire crosses **`>= 26%` galaxy systems** or provokes Starweave (never mindless map-painting) | Cap `12` hyper-fast evasive strike craft; EVERY ship/casualty permanently deducts `ark_souls` | **Surgical high-speed flagship boarding raids** (targets hegemon's Capital/Titan flagship!) & hit-and-run planetary relic raids (`0` permanent occupied planets); automatically withdraws after `12` months OR `15%` soul loss | Escort screen (`EscortIntercept`), disperse flagships, sign Star-Chart / Safe-Passage pact (`36m` truce); if souls drop `< 5_000`, retreats permanently into defensive isolation |

#### D2. `CrisisDirector` (`crisis_budget.rs`) — Multi-Crisis Coexistence Without Premature Extinction
- Lua-configurable `crisis_mode`: `Staggered` *(default)* | `Concurrent` | `Sandbox`.
- **2-Front Major Crisis Budget (`max_major_crisis_fronts = 2`)**:
  - Each active `VoidSwarm` `BroodInvasion` consumes **1** slot;
  - Each Wild Faction in `ActiveInvasion` (`SporeWaaagh`, `RiftIncursion`, `RelicCrusade`) consumes **1** slot (`ProphecyStrike` surgical raids are `0.5` / non-blocking low-footprint strikes);
  - Thus during Y008–Y044 up to 2 Wild Crusades can heat up the galaxy (typically Ironfang + Inversewake, or Silicant); during Y045–Swarm Purge, Void Swarm holds 1 slot while 1 Wild Faction can still wage active war (AND **wild factions are mutually hostile with Void Swarm** — Ironfang vs Swarm clashes emerge organically without ever breaking human anti-Swarm `TradePact` solidarity!); after Swarm `Purged`, Silicant `Gen.4+` Relic Crusades and surviving Wild Factions re-ignite Y065–Y100!
- **Y045 Last-Colony Survival Guard (Codex)**: Prior to Year 45 (`day < 16_200`), neither Wild Factions nor the CrisisDirector may target a human empire's sole remaining operational planet (preventing unfair early-game extinction of any of the 7 civilizations before the mid-game arc).
- **No Artificial Forced Peace on Swarm Wake**: Ongoing wild wars are no longer magically erased when Swarm activates; instead, `crisis_budget` simply stops launching *new* wild major fronts beyond the 2-slot cap!

### 3.5 Visual-First, Low-Text UI Integration (Zero JS Gameplay Math)
- **3D Multi-Deck Boarding Cutaway (`web/js/ship_deck_svg.js` + `web/js/ship_cutaway_tabs_ui.js`)**:
  - Reuses the exact 3-layer SVG deck renderer + elevator deck switcher (`D-1 / D0 / D+1 / D+2`)!
  - Overlays on each deck: breach-entry `FaceId` red/amber hull-cut badges, per-cell control tint (Blue defender / Red attacker / Amber contested frontline / Cyan depressurized vacuum), `ServiceTrunk` vertical shaft arrows, and **live external reinforcement shuttle arrows** on the ship perimeter!
  - Action bar (low-text visual chips, detailed logs folded inside `<details class="v2-fold">`):
    - 4 compact doctrine selectors (Ext-Off / Int-Off / Ext-Def / Int-Def);
    - **1-Click `🚀 呼叫外舰增援` button** listing ready same-system friendly/allied fleets with pre-computed Rust ETA, shuttle throughput, and estimated PD interception loss `%`;
    - 4 compact emergency buttons (`💨 前线抽真空`, `🔒 锁死深核`, `⚔ 精锐反冲`, `💥 启动自毁引信`).
- **Galaxy Map & Wild Faction Crisis Strip (`web/js/galaxy_v2_map.js` + `web/js/ground_wild_ui.js`)**:
  - Star systems clearly distinguish **Orbital Blockade (`🛰 仅制空·待登星`)** vs **Full Occupation (`🚩 已占领`)** vs **Wild-Occupied Colony (`☠ 铁牙孢子星 / 裂隙陷落星 / 硅枢铸炉星`)**;
  - Wild Faction panel shows live `invasion_phase` threat meter, active Crusade targets, held planets, and 1-click **"派兵清剿据点"** / **"技贸媾和"** / **"清扫腐化"** buttons.

---

## 4. Decision Log (Choices, Rejections & Attribution)

1. **Adopted `ForceLot` Unified Transfer Ledger (`Codex`) over Separate Boarding-Only `attacker_cohorts` (`Party A`)**:
   - *Rationale*: Separate boarding and landing pools invite double-booking exploits and subtle `OriginCohort` drift whenever a ship carrying Marines both reinforces a boarding fight and launches a landing. One atomic `ForceLot` table with `reserve/commit` enforces `0 persons` drift by construction.
2. **Adopted Single-Source `occupation.rs::derive_occupation` (`Codex`) over Ad-Hoc `military.rs` Patches (`Party A`)**:
   - *Rationale*: Writing `sys.occupied_by` in two different modules caused the exact `CompletedPlanetaryInvasions = 0` bug and risked war-score farming on repeated flips. Centralizing derivation + unique war-score event keys eliminates both bugs permanently.
3. **Adopted Non-Human Rift Vanguard + `wild_occupation_by` (`Party A`) over Human Pop-to-Chaos Conversion (`Codex`)**:
   - *Rationale*: Converting human `PlanetPopPool` citizens into a non-human faction (`uses_human_population = false`) creates fragile cross-ledger reconciliation when rebels die or are liberated. Keeping all wild armies strictly non-human while using `pl.wild_occupation_by` to freeze human economic output and feed wild ecological stock guarantees mathematical `0 persons` human drift while still delivering intense domestic Inversewake surface uprisings!
4. **Adopted 2-Front `CrisisDirector` (`Codex`) over Strict 1-Front Cap (`Party A`)**:
   - *Rationale*: Allowing `2` major crisis fronts (Swarm + 1 Wild Crusade, or 2 Wild Crusades pre/post-Swarm) guarantees Wild Factions remain genuinely felt across the entire century without collapsing back into "Swarm-only", while the Y045 last-colony guard and per-faction planet caps prevent premature civilization extinction.
5. **Adopted Phase 1 Ground Conquest FIRST (`Codex`) over Phase 1 Boarding First (`Party A`)**:
   - *Rationale*: Once planetary conquest genuinely consumes ground armies, every subsequent test of Phase 2 boarding reinforcements and Phase 3 wild invasions automatically exercises the real strategic trade-off between shipboard relief and planetary landings.
6. **Rejected**: Manual RTS squad micro-control, continuous 3D projectile/shuttle physics, separate 2D boarding editor, giving wild factions human currency/population accounts, and auto-conscripting allied ships without allied consent.

---

## 5. Open Risks Flagged for Wave 2 (`effort=high`) Blind Adversarial Review

Reviewers (Party A & Codex `gpt-6.3-astra`) are explicitly asked to ruthlessly attack these high-risk seams:
1. **Interaction Between `ForceLot` and Existing `ship_cohorts.rs` / `ground_warfare.rs` Data Structures**: Could maintaining BOTH `ForceLot` AND existing `ship_cohorts` / `ship_ground_slices` / `planet_forces` create a dual-source-of-truth desync bug? Should `ForceLot` be a lightweight transactional wrapper over existing slices, or the single stored source?
2. **Impact on Existing 284 Unit Tests & `military.rs` War/Peace Semantics**: Requiring ground invasion on every operational planet could stall AI wars in small test harnesses or break existing `military.rs` / `ai_sovereign_game.rs` / `two_century_7civ_swarm_bench` war-score assumptions (e.g., `Pre-Swarm War-Months`, `Containment War-Months`, `VoidSwarm` planet devouring & liberation!).
3. **Wild-Captured Human Ships (`Ironfang` Scrap Warhulks) & `wild_prisoner_custody` Lifecycle**: What happens if an Ironfang Warhulk holding 120,000 human prisoners is destroyed 30 years later, or Ironfang is purged, or the original human polity was defeated? Trace every `OriginCohort` accounting edge case!
4. **Performance Envelope (`<= 0.897 ms/day` Budget)**: Current 100-year bench is `387.7s` (`P95 = 9.69ms`) vs hard cap `420s` (`P95 <= 12.0ms`). Can persistent AI `InvasionTask` + frequent multi-deck boarding + 4 active wild invasion fleets stay strictly within `0.897 ms/day` average overhead without regressing P95?
5. **Boarding Friendly-Fire Auto-Suppression Exploit**: If boarding an enemy Titan automatically drops friendly fleet hull damage to 15%, could a human player/AI abuse "1 Marine sacrificial boarding" to turn off enemy/allied gunfire, or could defender counter-abuse `VentFrontline` / `ScuttleCharge`?
6. **Multi-Planet System Partial Occupation & Starweave / Silicant Triggers**: Could a system with 3 planets where attacker holds 2 and defender holds 1 stalemate forever, or could Silicant trigger `RelicCrusade` too late/never in low-tech seeds?

---

## 6. Phased MVP Roadmap & Quantified Acceptance Gates

| Phase | Scope | Mandatory Automated & Benchmark Gates |
|---|---|---|
| **Phase 0** *(Foundation)* | `occupation.rs`, `force_transfer.rs` (zero dual-truth), `ship/boarding_graph.rs`, `crisis_budget.rs`, `#[serde(default)]` schema & Lua config (`v2_rules.lua` / `v2_ai.lua`). | Old SQLite save roundtrip passes; all 284 existing tests pass (updating only explicitly superseded starbase-only occupation assertions); `0 HashMap/HashSet`, `0 f32/f64`. |
| **Phase 1** *(Mandatory Ground Conquest & AI Amphibious Tasks)* | Decouple `orbital_control_by` vs `occupied_by`; fix `control_power > 0` ground gate; orbital blockade/bombardment; persistent event-driven AI `InvasionTask` + wild enclave crusades. | Dedicated unit tests for uninhabited vs operational-planet conquest, blockade attrition, war-score dedup; 100y bench: **`CompletedPlanetaryInvasions >= 15`**, **`0`** bloodless annexations of operational planets, `>= 3` distinct ground branches actively fighting, `0` drift. |
| **Phase 2** *(3D Multi-Deck Frequent Boarding & Live External Reinforcements)* | 3D multi-deck `boarding_combat.rs`, 4 internal/external doctrines, `RequestBoardingSupport` + `DispatchBoardingWave` (shared PD + integer remainder + mid-battle arriving ship relief), `TriggerBoardingEmergency` (`VentFrontline`/`SealCore`/`CounterSortie`/`ScuttleCharge`), single-exit `conclude_boarding_campaign`, `SeatView` + `sc-cli` + `ship_deck_svg.js` UI. | Unit tests for 3-day gunfire-stall trigger, mid-battle friendly relief reversal, carrier retreat/sinking zero-drift, vent vacuum gate (`GenePaladin`/`VoidRanger` immune), scuttle 2-day disarm window, `ego-browser` QA; 100y bench: **valid boarding campaigns `>= 40`** (`>= 20` multi-deck), **external reinforcement waves `>= 20`** (both attack & defense active, incl. newly arrived relief fleets), **intact hull captures `>= 5`**, `0` drift. |
| **Phase 3** *(Four-Faction Asymmetric Wild Invasions & Multi-Crisis Balance)* | Upgrade `Ironfang` (`SporeWaaagh` + boarding + spore planets), `Inversewake` (`RiftIncursion` + domestic surface uprisings), `Silicant` (`RelicCrusade` + tribute pact), `Starweave` (`ProphecyStrike` + strict soul conservation) + `CrisisDirector` 2-front budget + UI/CLI. | Unit tests for all 4 invasion arcs, wild planet occupation & liberation `0` drift, Starweave soul conservation; **100y bench (base seed + multi-seed spot check)**: Ironfang/Inversewake/Silicant each launch `>= 2` real crusades/uprisings with real surface battles; Starweave launches `>= 2` surgical strikes with clean withdrawals; human polities achieve **`purges >= 1`**; Y045 all 7 civs alive; Void Swarm still playable to `Purged`; **`0 mCr` money drift, `0 persons` cohort drift, `P95 <= 12.0ms/day`, runtime `<= 420s`**. |
