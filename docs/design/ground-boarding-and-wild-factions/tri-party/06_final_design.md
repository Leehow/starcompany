# Stage 6 Final Hardened Design: Ground & Boarding Warfare, Multi-Branch Corps & Four Original Wild Factions

## 1. Review Closure Matrix (Closing 100% of Party A + Codex `BLOCKER` & `MAJOR` Findings)

| ID | Source | Severity | Resolution Status | Hardened Design Fix |
|---|---|---|---|---|
| **A-B1 / M6** | Party A + Codex | BLOCKER / MAJOR | **Accepted & Fixed** | ZERO new `AccountId` variants! All Wild Faction contracts settle directly through existing `Polity`/`Corp`/`Households`/`AccountId::Escrow` accounts (0 monetary deflation, 0 `External` drift). `PurgeRiftCorruption` strictly requires `corruption_bp > 0` and scales stability restoration to actual corruption purged. |
| **A-B2 / C-B1** | Party A + Codex | BLOCKER | **Accepted & Fixed** | Add `#[serde(default)] pub ground_training_persons: i64` and `#[serde(default)] pub ground_garrison_persons: i64` to `PlanetPopPool` (summed inside `total_persons()`). `naval_reserve_persons` is strictly free reserve; recruitment atomically moves `naval_reserve_persons -> ground_training_persons -> ground_garrison_persons`, completely preventing `demobilize_crew` or `assign_ship_crew` from double-spending ground troops. |
| **C-B2** | Codex | BLOCKER | **Accepted & Fixed** | Track exact `(origin_planet, unit_kind, heads)` in `GroundUnitSlice` for planet garrisons, shipboard embarked units (`ship_ground_slices`), and active planetary invasions (`attacker_slices`). Every casualty deducts strictly from the exact `(origin_planet, unit_kind)` slice AND the matching `PlanetPopPool` / `ShipOriginCohort` row (0 origin misattribution, 0 person drift). |
| **C-B3 / C-B4** | Codex | BLOCKER | **Accepted & Fixed** | Every multiplier divides by `10_000` individually in checked `i128` arithmetic (0 dimension explosion). Rebalanced per-100-head frontage (`LineInfantry=1`, `VoidBreacher=1`, `SubterraneanSapper=1`, `ExoHazmatRanger=1`, `MechanizedArmor=2`, `SiegeArtillery=2`, `GenePaladin=4`) and exact `Defense`/`Control`/`Counter` math. Verified by automated equal-cost tests: `GenePaladin` dominates narrow `ShipCorridorZeroG` (`W=6`) while combined-arms `MechanizedArmor + SiegeArtillery` decisively defeats equal-cost `GenePaladin` in `OpenPlainsArid` (`W=40`)! |
| **C-B5** | Codex | BLOCKER | **Accepted & Fixed** | Explicit separation of `orbital_controller` (`sys.occupied_by`) and planetary `surface_controller` (`PlanetGroundForces.surface_controller`) with full campaign lifecycle: capturing fortified capitals/planets grants decisive warscore & disables planetary resistance, while orbital blockade progressively wears down isolated enemy garrisons so AI wars never deadlock. |
| **A-B3 / C-B6** | Party A + Codex | BLOCKER | **Accepted & Fixed** | Unified `is_non_civilized_polity(pid)` & `FactionCombatCapabilities { uses_human_population, can_board, can_be_boarded, can_capture_hull }`. Wild faction fleets (`crew_nominal = 0`, 0 entries in human `ship_cohorts`) carry independent non-human boarding garrisons (`wild_ship_units`), CAN engage in boarding and planetary raids, and are cleanly filtered from `current_civilized_galaxy_fleet_power`, human diplomacy, `space_city.rs`, and `vic3_economy.rs`. |
| **C-M1** | Codex | MAJOR | **Accepted & Fixed** | `boarding_combat.rs` divides a fleet's available boarding unit slices strictly across `contested_cells.len()` before invoking `ground_warfare::resolve_front_round`, preventing multi-cell firepower duplication. |
| **C-M2** | Codex | MAJOR | **Accepted & Fixed** | Complete 19-unit × 6-theater integer table (`10_000 = 1.00x`) + independent `vacuum_toxic: bool` survival gate (unsealed units take `3_500 bp` combat penalty & daily vacuum attrition when exposed without sealed support) mapped directly from `PlanetSurfaceProfile` (`SurfaceTerrainKind`, `ClimateZone`) + `boarding_combat.rs` deck flags. |
| **C-M3** | Codex | MAJOR | **Accepted & Fixed** | Hard training-slot cap per planet (`1` active `GenePaladin` crucible batch per planet at a time, `2` parallel standard batches), explicit material BOM (`alloys`, `superconductors`, `armor_plate`, `rare_gas`), locked doctrine snapshot per training order (zero graduation-day switching exploit), and monthly Cr upkeep (`Polity -> Households`) + unsupplied `GenePaladin` bio-stabilizer degradation. |
| **C-M4 / C-M5 / A-M3** | Party A + Codex | MAJOR | **Accepted & Fixed** | Strict negative-feedback resource equations for all 4 Wild Factions (one-time battle salvage IDs + `-8%/mo` idle infighting for Ironfang; finite `ark_souls` with loss-budget refusal for Starweave; enclave ore-bounded forge output for Silicant; corruption-consuming raids with `180d` cooldown for Inversewake). Deterministic enclave fallback matching; activates at Year 3 (`month >= 36`) on maps `>= 36` systems (with explicit test trigger `spawn_wild_factions_now`) so Day-0 genesis invariants stay 100% intact. |
| **C-M7** | Codex | MAJOR | **Accepted & Fixed** | Clean `SeatCommand` suite (`ConfigureGroundDoctrine`, `RecruitGroundRegiment`, `EmbarkGroundForces`, `LaunchPlanetaryInvasion`, `InteractWildFaction`, `PurgeRiftCorruption`), automatic legacy `Marine` cohort migration (`reconcile_ship_ground_slices`), full `schema_catalog()` exhaustiveness, `diff_seat_views`, CLI `render.rs`, and zero-math `web/js/ground_wild_ui.js`. |
| **Scope Control** | Codex §3 | Scope | **Accepted & Fixed** | Do NOT inject an arbitrary 38%-target artificial Swarm Director; instead externalize `void_swarm_scale_cap_bp` cleanly into `V2RulesConfig`/`v2_rules.lua` (defaulting to verified `4_150`) and fix only the ordering race in `engine.rs` where `receivership_active` was checked before `banking::recover_month`. |

---

## 2. Authoritative Module Layout & Execution Order

### New Modules
1. `crates/sc-core/src/v2/ground_warfare.rs`
   - `GroundUnitKind` (7 Human + 12 Wild = 19 original units)
   - `CombatTheater` (6 theaters) + `vacuum_toxic: bool` survival gate
   - `UnitStats`, `theater_adaptability_bp(unit, theater)`, `counter_mult_bp(att, def, theater)`
   - `GroundDoctrineConfig` (`training_rigor`, `env_kit`, `paladin_lineage`)
   - `GroundUnitSlice { origin_planet, unit_kind, heads }` (100% conserved human origin-branch ledger)
   - `GroundTrainingOrder`, `PlanetGroundForces`, `PlanetaryGroundCampaign`, `GroundWarfareBook`
   - Pure-integer Finite-Frontage resolver `resolve_front_round(...)` shared by BOTH planetary invasions and `boarding_combat.rs`!
   - Daily tick `step_ground_warfare_day` & Monthly upkeep/supply settlement `settle_ground_warfare_month`
   - AI planner `plan_ai_lord_ground_warfare_commands`
   - Full `ViewGroundWarfareSummary` projection (zero JS math)
2. `crates/sc-core/src/v2/wild_factions.rs`
   - 4 Original Wild Factions:
     - `ironfang_holds` (**铁牙孢子战帮**)
     - `starweave_court` (**织星古舟遗裔**)
     - `silicant_concord` (**硅枢铸炉修会**)
     - `inversewake_covenant` (**裂隙熵蚀战团**)
   - `WildFactionId`, `WildFactionState`, `WildContractRecord`, `WildFactionsBook`
   - Unified `is_wild_faction_polity(pid)` & `is_non_civilized_polity(pid)` + `FactionCombatCapabilities`
   - Daily tick `step_wild_factions_day` & Monthly ecology/corruption/raid tick `settle_wild_factions_month`
   - Interactions (`trade_charts`, `hire_escort`, `relic_forge_exchange`, `redirect_tribute`, `declare_crusade`) + `purge_rift_corruption`
   - Full `ViewWildFactionsSummary` projection (zero JS math)
3. `web/js/ground_wild_ui.js`
   - Zero-math `morphHtml` UI panels for **「多兵种陆战/跳帮军团与行星战区总署」** (doctrine configurator, 7-branch recruitment with environment/counter preview, embarkation, active ground invasions) and **「星海四大野生阵营与异端腐化态势」** (enclave status, signature units, trade/charter/crusade actions, planetary entropy purge), integrated into `web/js/lord_ui.js` and `web/js/corp_v2_ui.js` (Relic Forge Exchange!).

---

## 3. Verification Gates Before Commit & Push

1. `rg -n "\b(HashMap|HashSet)\b" crates/sc-core/src/v2/ | rg -v "//"` -> `0` matches.
2. `node --check web/js/*.js web/assets/planet/planet_model.js` -> `ALL_JS_OK`.
3. `cargo test --release --workspace` -> 100% pass, 0 warnings, explicitly verifying:
   - Equal-cost Narrow Ship Corridor (`W=6`): `GenePaladin` dominates `VoidBreacher`/`LineInfantry` (`>= 75%` remaining power);
   - Equal-cost Open Plains (`W=40`): combined-arms `MechanizedArmor` + `SiegeArtillery` decisively defeats `GenePaladin`;
   - Extreme Cold / Heat / Subterranean / Vacuum-Toxic biome adaptability & survival gate;
   - Exact `(origin_planet, unit_kind)` population conservation across recruitment, washout (`GenePaladin` 1000->100+900), embarkation, boarding casualties, planetary invasion, and capture (`0 persons` drift, `0 mCr` SFC drift);
   - All 4 Wild Factions waking, raiding, signing SFC-conserved contracts, spreading & purging Rift Corruption, fielding signature units, and genuine permanent destruction when purged!
4. Full 100-Year (`36,000` days) `two_century_7civ_swarm_bench 100 45` with all 7 empires + 7 MegaCorps + 4 Wild Factions + Void Bio-Swarm: `0 mCr` / `0 persons` drift, `< 600s`, active Wild Faction raids/contracts/purges & ground campaigns, Swarm `Purged`, healthy post-Swarm multipolarity.
5. Live `sc-server` + `sc-cli` E2E test exercising `configure_ground_doctrine`, `recruit_ground_regiment`, `embark_ground_forces`, `interact_wild_faction`, and `state`.
6. Update `README.md` & `docs/MASTER_ARCHITECTURE_AND_AGENT_GUIDE.md` and push to BOTH `origin/main` and `Littleyd/stellaris-headless:starcompany`.
