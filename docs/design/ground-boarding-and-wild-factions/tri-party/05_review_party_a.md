# Party A Blind Adversarial Red-Team Review of `04_merged_design_v1.md`

## Verdict: CONDITIONAL PASS — 3 BLOCKERs & 4 MAJORs Must Be Hardened Before Coding

### BLOCKER 1: `AccountId::WildEnclave(faction_id)` Breaks `Ledger::verify_invariants()` If Credits Become Trapped or Unregistered
- **Failure Trace**: Adding a brand-new `AccountId` enum variant touches every exhaustive match on `AccountId` across `ledger.rs`, `banking.rs`, `vic3_economy.rs`, `exchange.rs`, and SQLite snapshots, AND if a Wild Faction becomes `Purged / Exiled`, any Credits sitting inside `AccountId::WildEnclave` become permanently deadlocked out of the galaxy's money supply (causing chronic monetary deflation over 100 years!).
- **Hard Fix**: Do **NOT** invent a dead-end `AccountId::WildEnclave`! Every Wild Faction economic interaction MUST recycle Credits directly back into living human circulation on settlement (`Polity -> Households` of host/nearest border system for Inquisition Purge / mercenaries / contraband brokers, or `Polity -> Corp` / `Market` when purchasing Relic Forge R&D or Star-Charts) — OR if held temporarily during an active escort contract, use existing `AccountId::Escrow(contract_id)` which already enforces `I3` / `I4` zero-balance terminal cleanup! Zero new `AccountId` variants, zero monetary deflation, 100% save compatibility!

### BLOCKER 2: `PlanetGroundForces` Double-Counting Risk Against `PlanetPopPool::naval_reserve_persons`
- **Failure Trace**: `04_merged_design_v1.md §2.5` says "Standing ground regiments are sub-allocated `<= pool.naval_reserve_persons`". Look what happens when `military::assign_ship_crew` or `military::embark_persons_to_ship` draws from `pool.naval_reserve_persons` without knowing `ground_forces` reserved those heads! `pool.naval_reserve_persons` drops BELOW `sum(branch_heads)` -> negative invariant violation or phantom free soldiers!
- **Hard Fix**: Enforce a strict **atomic clamp / synchronization invariant** OR keep ground training & standing regiments reconciled inside `ground_warfare`:
  - Specifically: whenever `ground_warfare` allocates/deducts soldiers OR at the start of every `step_ground_warfare_day` / `embark_ground_forces` / `launch_planetary_invasion`, enforce:
    - Option A (Cleanest & 100% Exact): Add `#[serde(default)] pub ground_garrison_persons: i64` to `PlanetPopPool` (included in `PlanetPopPool::total_persons()`, so `civilian + training + naval_reserve + demob + assigned_ship + ground_garrison == total_persons`!).
    - Wait: check EVERY place that reads `PlanetPopPool::total_persons()`! `total_persons()` is a single method on `PlanetPopPool` (`types.rs`)! Adding `ground_garrison_persons: i64` with `#[serde(default)]` means:
      - Recruiting a ground regiment transfers `heads` atomically from `pool.naval_reserve_persons` -> `pool.ground_garrison_persons` (`total_persons()` changes by `0`!);
      - `military::assign_ship_crew` can NEVER accidentally steal trained `GenePaladin` or `MechanizedArmor` crews from `naval_reserve_persons`!
      - `EmbarkGroundForces` moves `heads` atomically from `pool.ground_garrison_persons` -> `pool.assigned_ship_persons` + `ship_cohorts` (`ShipCohortRole::Marine`) + `ship_embarked_units[ship_id][unit_kind]` (`total_persons()` changes by `0`, AND `sum(ship_cohorts) == assigned_ship_persons` stays 100% exact!);
      - Ground casualties deduct `dead` from `branch_heads` AND `pool.ground_garrison_persons` AND telescope `PlanetNode.population` via `PERSONS_PER_POP` -> `0 persons` drift guaranteed by construction!
      - For `GenePaladin`: reserving `1,000` candidates moves `1,000` from `naval_reserve_persons` -> `ground_garrison_persons` (in training); on graduation, `100` become active `GenePaladin` in `ground_garrison_persons` and `900` move right back to `naval_reserve_persons`! `0` persons lost, `0` double counting!

### BLOCKER 3: Wild Faction Polities Interfering With Existing 7-Civ Diplomacy, Victory, SpaceCity & `void_swarm` Counters
- **Failure Trace**: If the 4 Wild Factions are inserted directly into `world.polities` (like `void_swarm`), every existing loop iterating `world.polities.values()` — including `void_swarm_threat_bp_for_polity`, `current_civilized_galaxy_fleet_power`, `ai.rs` diplomatic proposals, `ai_sovereign_game.rs` `B2` coalitions, `two_century_7civ_swarm_bench.rs` `civs` counter, `space_city.rs`, `vic3_economy.rs` markets, and `military.rs` logistics — will think there are 11 human empires instead of 7!
- **Hard Fix**: Introduce a single authoritative predicate **`is_non_civilized_polity(polity_id: &str) -> bool`** (returning `true` for `void_swarm` AND the 4 wild faction IDs `ironfang_holds`, `starweave_court`, `silicant_concord`, `inversewake_covenant`!).
  - Better yet: filter `is_non_civilized_polity` cleanly at EVERY polity loop (`military.rs` zero-credit bio/wild logistics, `void_swarm.rs` civilized power & permanent war exclusions, `ai.rs` / `ai_sovereign_game.rs` standard human diplomacy, `space_city.rs`, `vic3_economy.rs` tax/market loops, `two_century_7civ_swarm_bench.rs` living human civ count) AND give wild factions their own `wild_factions::step_wild_factions_day` / `settle_wild_factions_month` AI instead of running human sovereign AI on them!

### MAJOR 1: `SystemNode` Starbase Siege vs `PlanetaryGroundCampaign` Ownership Race
- **Failure Trace**: What if `empire_A` occupies `sys_X` orbitally, starts a `PlanetaryGroundCampaign` on `planet_X`, and then `empire_B` (or a wild faction) defeats `empire_A`'s fleet in orbit?
- **Hard Fix**: Each day in `step_ground_warfare_day`, verify whether the invading polity still has orbital ships or an active beachhead; if the attacker has `0` embarked/landed troops left, end the campaign cleanly (defender victory). If the defender's planet flips owner via peace treaty, abort active ground campaigns on that planet cleanly and evacuate surviving embarked attackers back to their ships!

### MAJOR 2: `boarding_combat.rs` Shipboard Marine Casualty Sync With `ship_embarked_units`
- **Failure Trace**: In `boarding_combat.rs`, casualties are deducted from `ship_cohorts` (`ShipCohortRole::Marine`). If `ship_embarked_units[ship_id]` (the per-branch breakdown) is NOT deducted proportionally via Hamilton largest-remainder on every boarding casualty & prize-guard transfer, `sum(ship_embarked_units)` will diverge from `count_ship_role_persons(Marine)`!
- **Hard Fix**: Wrap `ground_warfare::reconcile_ship_embarked_units(world, ship_id)` so any untracked legacy `Marine` heads default to `LineInfantry`/`VoidBreacher` and any casualty/transfer/capture proportionally trims `ship_embarked_units` to match exact `Marine` cohort count!

### MAJOR 3: Wild Faction Enclaves Must Never Spawn on Small Test Maps (`system_count <= 30`) or Break Existing `galaxy_gen` / `void_swarm` Unit Tests!
- **Failure Trace**: Dozens of existing unit tests (`military.rs`, `void_swarm.rs`, `engine.rs`, `planetary.rs`) create 24–36 system or 7-empire maps and assert `assert_eq!(world.polities.len(), 7)` (`seven_empire_new_world_spawns_symmetric_seven_megacorps_zero_sfc_and_cohort_drift`)!
- **Hard Fix**:
  - **CRITICAL CATCH!!** `void_swarm.rs:1714` LITERALLY ASSERTS `assert_eq!(world.polities.len(), 7);` right after `new_world_v2`!!
  - Therefore, the 4 Wild Factions MUST wake up / materialize **after Day 360 (Year 1+ / Year 3)** (just like `void_swarm` only inserts `void_swarm` into `world.polities` upon breach, NOT at Day 0 `new_world_v2`!) — AND `wild_factions.enabled` activates on standard maps (`systems >= 36`) at Year 3 (or explicitly via `spawn_wild_factions_now(&mut world)` in unit tests!), so:
    1. `new_world_v2` STILL has exact `polities.len() == empire_count` (`7` on 7-civ maps!) -> **0 existing genesis tests break!**
    2. Years 1–3 starter colonization & player tutorials run smoothly without a wild raider blowing up a Day-10 colony ship!
    3. Starting Year 3 (`month >= 36`), all 4 Wild Factions establish their outer enclaves & begin dynamic frontier raids, contracts, relic exchanges, and corruption plots across the next 97 years!

### MAJOR 4: Adaptive Swarm Director Must Respect `vtruth` / Zero Artificial Cheating & Preserve Pure-Integer Smoothness
- **Failure Trace**: Abrupt step-changes at `swarm_share == 35%` could cause oscillation.
- **Hard Fix**: Use a smooth piecewise-linear integer ramp in `void_swarm.rs` keyed on `hive_systems / total_systems` and `weakness_intel_bp` (both public observable state!), externalized cleanly into `V2RulesConfig` (`v2_rules.lua`) with `#[serde(default)]`!
