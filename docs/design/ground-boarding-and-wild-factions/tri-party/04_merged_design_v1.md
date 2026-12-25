# Stage 4 Merged Design v1: Ground & Boarding Warfare, Multi-Branch Corps, Original Wild Factions & Adaptive Swarm Director

> **Synthesis Attribution**: Merges Party A's codebase-grounded `OriginCohort`/SFC zero-breakage integration, Planetary Garrison/Doctrine customization, and Adaptive Swarm Director with Codex (`gpt-6.3-astra`)'s Kill/Breakthrough/Control tri-axis, Finite Frontage (`W`) pure-integer combat kernel, 7 human branches + 12 wild faction signature units, independent vacuum/toxic survival gate, and asymmetric negative-feedback wild-faction reproduction functions.

---

## 1. Comparison & Resolution Matrix

| Design Axis | Party A (Host) | Party B (Codex `gpt-6.3-astra`) | Merged Decision & Rationale |
|---|---|---|---|
| **Human Branch Roster** | 6 branches (`Line`, `VoidBreacher`, `MechArmor`, `SiegeArtillery`, `ExoHazmat`, `GenePaladin`) | 7 branches (adds `SubterraneanSapper` separate from `ExoHazmat`) | **Adopt 7 human branches** (Codex) — clearly separates subterranean/bunker engineering (`穴城工兵旅`) from extreme-climate/vacuum specialists (`寂空极境游骑兵`). |
| **Super-Soldier Constraint** | `100` elites from `2,000` candidates + heavy gear/Cr + artillery/armor counter | `Kill=850 / Def=520 / Control=25`, finite frontage `W`, `720d` training, supply-linked bio-stabilizer decay | **Combine both**: `100`-head elite squads (`GenePaladin` / `曜髓基因禁卫`), `1,000` manpower draft yields `100` elites + `900` returned to `naval_reserve_persons` (0 person drift!), `540d` base training (configurable via doctrine), `Kill=850 / Def=520 / Control=25`, immune to entropy/morale shock, decays if unsupplied, hard-countered by open-field `MechanizedArmor`/`SiegeArtillery`. |
| **Combat Kernel & Frontage** | Pairwise counter + theater multiplier | Finite Frontage (`W`: `OpenMegaBay=24`, `Honeycomb=6`, `Citadel=3`, Surface=`24..40`) + `Kill/Def/Control` + deterministic `i128` remainder casualties | **Adopt Codex's Finite Frontage pure-integer kernel (`ground_warfare::resolve_front_round`)** shared by BOTH `boarding_combat.rs` and planetary ground campaigns! |
| **Orbital vs Planetary Occupation** | Keep `starbase_hp==0` orbital control + add `GroundCampaign` overlay | Split `OrbitalControl -> Beachhead -> Contested -> Occupied (30d)` | **Adopt Party A's non-breaking two-layer split**: `sys.occupied_by` remains Orbital Control (preserving all 273 existing tests & naval warscore), while every operational planet tracks `surface_controller` / `PlanetGarrisonState` + active `PlanetaryGroundCampaign`! Planetary invasion is required to fully conquer/plunder fortified worlds or clear Wild Faction strongholds, and orbital siege gradually wears down isolated unsupplied garrisons so AI wars never permanently deadlock. |
| **Population Conservation** | Ground regiments sub-allocated from `PlanetPopPool::naval_reserve_persons`; embarked troops synced with `ShipOriginCohort::Marine` | `Formation` with `CohortSliceId` + casualty debt | **Adopt Party A's zero-drift sub-ledger + Codex's exact casualty tracking**: Planet garrisons track exact `BTreeMap<GroundUnitBranch, i64>` strictly `<= pool.naval_reserve_persons` (casualties deduct simultaneously from branch heads & `naval_reserve_persons` + `PlanetNode.population` via `PERSONS_PER_POP` telescoping); Ship embarked troops track `BTreeMap<GroundUnitBranch, i64>` strictly summing to `Marine` cohort headcount (`verify_all_ship_cohorts_conserved()` stays 100% invariant with 0 drift!). |
| **4 Original Wild Factions** | 4 original factions, 2 units each, non-SFC outer enclaves | 4 original factions, **3 units each** (12 wild units!), distinct negative-feedback reproduction laws (scrap+infighting / finite ark / mineral forge / bounded unrest-consumption) | **Adopt Codex's 4 asymmetric reproduction laws + 12 wild units** with 100% StarCompany original Chinese/English naming (`铁牙孢子战帮 Ironfang Holds`, `织星古舟遗裔 Starweave Court`, `硅枢铸炉修会 Silicant Concord`, `裂隙熵蚀战团 Inversewake Covenant`). |
| **SFC Credit Conservation** | Real escrow/transfer accounts (`External` = `0 mCr`) | Strict `Funded -> Settled / Refunded` contract state machine | **Adopt strict SFC state machine**: Wild faction diplomatic contracts (`MercenaryEscort`, `RelicForgeExchange`, `BountyCrusade`, `InquisitionPurge`) transfer real Credits strictly between `Polity`/`Corp`/`Households` and dedicated `AccountId::WildEnclave(faction_id)` (initialized with `0 Cr` at genesis; spends earned credits back into human markets/households — strictly `0 mCr` External drift!). |

---

## 2. Unified Ground & Boarding Warfare Architecture (`crates/sc-core/src/v2/ground_warfare.rs`)

### 2.1 Complete 19-Unit Catalog (`GroundUnitKind` = 7 Human + 12 Wild)

All combat stats scaled in integer basis points relative to `100` baseline (`100` = `LineInfantry` per soldier; `Control` = occupation/pacification weight; `Frontage` = width consumed per `1,000` soldiers):

| `GroundUnitKind` | Owner | Chinese Name | Attack | Defense | Control | Frontage /1k | Train Days | Cr/1k Upkeep | Key Special Trait |
|---|---|---|---:|---:|---:|---:|---:|---:|---|
| `LineInfantry` | Human | 驻界步军 | 100 | 100 | 100 | 10 | 30 | 2.0 | Cheap garrison backbone; unsealed in vacuum |
| `VoidBreacher` | Human | 裂舱破壁突击队 | 155 | 115 | 55 | 10 | 75 | 4.5 | Corridor breaching `1.50×`, vacuum sealed |
| `MechanizedArmor` | Human | 岩盾重装装甲团 | 215 | 265 | 60 | 22 | 120 | 9.5 | Open-field shock; `0` in narrow ship corridors |
| `SiegeArtillery` | Human | 远震重炮兵团 | 265 | 60 | 20 | 18 | 110 | 8.0 | Destroys armor/bunkers/open elites; `0` in ship corridors |
| `SubterraneanSapper` | Human | 穴城工兵旅 | 115 | 140 | 85 | 10 | 85 | 4.0 | Cave/bunker master `1.55×`, demolishes forts & ambushes armor |
| `ExoHazmatRanger` | Human | 寂空极境游骑兵 | 130 | 125 | 65 | 10 | 95 | 5.5 | Cold/Heat/Vacuum master `1.35–1.50×`, hunts artillery |
| `GenePaladin` | Human | **曜髓基因禁卫** | **850** | **520** | **25** | **4** | **540** | **42.0** | `100`-head squads (`1k` recruits -> `100` elites + `900` return to reserve); immune to entropy dread; requires steady `superconductors`/`rare_gas` or degrades |
| `IronfangMob` | Ironfang | 铁牙裂颅潮 | 110 | 85 | 45 | 8 | — | — | Scrap-spore boarding frenzy (`+30%` in corridors/momentum); weak in vacuum/cold |
| `IronfangSlagLobber` | Ironfang | 熔屑轰击手 | 175 | 75 | 25 | 14 | — | — | Area suppression vs infantry; fragile vs flankers |
| `IronfangJuggernaut` | Ironfang | 拼甲巨躯兽 | 290 | 280 | 40 | 20 | — | — | Heavy scrap juggernaut; crushed by `SiegeArtillery` |
| `StarweaveBlade` | Starweave | 折光暗影刃 | 260 | 95 | 25 | 6 | — | — | Blinding ambush, shreds `SiegeArtillery` (`1.90×`); fragile to sustained crossfire |
| `StarweaveVoidStrand` | Starweave | 悬丝真空潜队 | 235 | 130 | 35 | 6 | — | — | Master of zero-G/vacuum ship boarding (`1.55×`) |
| `StarweaveCrystalGuard` | Starweave | 星辉灵晶卫 | 295 | 310 | 45 | 8 | — | — | Tiny-headcount crystal-construct bulwark |
| `SilicantCyberGuard` | Silicant | 炉誓义体军 | 145 | 155 | 75 | 10 | — | — | **100% immune to Vacuum/Toxic/Cold/Heat** (`1.35–1.45×`) |
| `SilicantAnvilWalker` | Silicant | 深砧步行炮座 | 320 | 310 | 40 | 24 | — | — | Devastating open-field heavy siege walker (`1.55×` vs armor/open elites); `0` in ship corridors |
| `SilicantSearAdept` | Silicant | 灼印机舱修士 | 190 | 145 | 45 | 8 | — | — | Shipboard reactor/corridor sabotage specialist (`1.45×`) |
| `InverseHushZealot` | Inversewake | 噤声熵蚀信徒 | 95 | 75 | 40 | 8 | — | — | Inflicts **`-25%` entropy morale dread** on non-elite/non-cyber units |
| `InverseRiftStalker` | Inversewake | 裂相暗潮猎手 | 220 | 125 | 35 | 8 | — | — | Urban & corridor terror ambushers |
| `InverseBoneGuard` | Inversewake | 逆骨重甲战卫 | 420 | 340 | 40 | 6 | — | — | Corrupted shock champions; **hard-countered by `GenePaladin` (`1.85×`)** |

### 2.2 Six Theaters (`CombatTheater`) + Independent `Vacuum/Toxic` Survival Gate
1. `ShipCorridorZeroG` (`boarding_combat.rs` cells; frontage: `OpenMegaBay=24`, `HoneycombCellDeck=6`, `ArmoredCitadelVault=3`; `depressurized` sets `vacuum_toxic=true`).
2. `UrbanMetropolis` (`continental`, `ocean`, `tropical`, high-pop capitals; frontage=`30`).
3. `OpenPlainsArid` (`savanna`, `arid`, `FertilePlains`, `AridDesert`; frontage=`40`).
4. `ExtremeCold` (`tundra`, `frozen`, `GlacialIce`, `PolarFrigid`; frontage=`26`).
5. `ExtremeHeatVolcanic` (`molten`, `VolcanicRift`, scorching desert; frontage=`24`).
6. `SubterraneanCavern` (`alpine`, `HighlandMesa`, `barren`/`asteroid` tunnels, fortified planetary citadels; frontage=`18`).
- **Independent `vacuum_toxic: bool` Gate**: Set `true` for `barren`/`asteroid`/`ToxicHaze`/depressurized decks. Unsealed units (`LineInfantry`, `IronfangMob`, `InverseHushZealot`) suffer a hard `40%` (`4_000 bp`) emergency-seal survival cap (and `0` offensive deployment into vacuum without sealed support!).

### 2.3 Non-Transitive Counter Edges (`counter_mult_bp(att, def, theater)`)
- `MechanizedArmor` / `SilicantAnvilWalker` → `GenePaladin` / `LineInfantry` in Open/Urban: **`18,000–22,000 bp`** (`1.80×–2.20×`)
- `SiegeArtillery` / `SilicantAnvilWalker` → `MechanizedArmor` / `IronfangJuggernaut` / `GenePaladin` (open surface): **`17,500–19,000 bp`** (`1.75×–1.90×`)
- `VoidBreacher` / `ExoHazmatRanger` / `StarweaveBlade` → `SiegeArtillery` / `IronfangSlagLobber`: **`18,500–21,000 bp`** (`1.85×–2.10×`)
- `SubterraneanSapper` → `MechanizedArmor` / `SilicantAnvilWalker` in Urban/Subterranean: **`18,500 bp`** (`1.85×`)
- `GenePaladin` → `LineInfantry` / `VoidBreacher` / `IronfangMob` / `InverseHushZealot` / `InverseBoneGuard`: **`16,500–21,000 bp`** (`1.65×–2.10×`) + **100% immunity to Entropy Dread**!
- `LineInfantry` → `SubterraneanSapper` / `StarweaveBlade` in sustained Urban/Open attrition: **`13,500 bp`** (`1.35×`)

### 2.4 Unified Pure-Integer Combat Resolver (`resolve_front_round`)
- Given `FrontSnapshot` (`theater`, `vacuum_toxic`, `frontage_limit`, `fort_level`, attacker & defender unit maps, doctrine bonuses, supply flags):
  1. **Frontage Allocation**: Deterministic priority order (specialists matching theater first -> heavy shock -> line infantry) fills up to `frontage_limit` (`sum(engaged_k * frontage_per_k) <= frontage_limit * 10`). Units beyond frontage sit in reserve (zero direct damage output, zero front-line casualties until rotated in!).
  2. **Simultaneous Exchange in `i128`**: Computes effective firepower `P_i = engaged_i * atk_i * theater_mult * vacuum_mult * doctrine_mult * morale_mult` divided by `10_000`, applies pairwise `counter_mult_bp(i, j, theater)`, converts into exact integer casualties `L_j` with deterministic remainder accumulation (no rounding exploit from splitting/merging squads!).
  3. **Integration**:
     - `boarding_combat.rs`: Calls `ground_warfare::compute_boarding_force_power_and_casualties(...)` per contested cell, replacing generic Marine headcounts with real unit composition × deck theater × frontage!
     - `ground_warfare::step_ground_warfare_day`: Advances training queues (`GroundTrainingOrder`), daily planetary invasions (`PlanetaryGroundCampaign`), garrison recovery, and orbital siege attrition on blockaded enemy planets.

### 2.5 Zero-Drift Population & SFC Accounting
- **Recruitment (`RecruitGroundRegiment`)**:
  - Draws `heads` (`1,000` multiples) from `PlanetPopPool::naval_reserve_persons` into `PlanetGroundForces.training_queue` (tracked as allocated reserve manpower — `total_persons()` unchanged!).
  - Deducts real Credits (`Polity -> Households` training pay + local market `alloys`/`superconductors`/`armor_plate`/`rare_gas` equipment purchase -> **100% SFC conserved**!).
  - For `GenePaladin`: reserving `1,000` candidates enters `540d` Crucible; upon completion, `100` become active `GenePaladin` elites and `900` return to general `naval_reserve_persons` as veteran auxiliaries -> **0 persons ever created or lost**!
- **Embarkation (`EmbarkGroundForces` / automatic boarding embark)**: Moves troops from `PlanetGroundForces` into `ship_cohorts` (`ShipCohortRole::Marine`) via existing `embark_persons_to_ship` AND updates `ship_embarked_units[ship_id]` so `sum(ship_embarked_units[ship_id]) == marine_persons`!
- **Casualties**: Deducted simultaneously from `PlanetGroundForces` / `ship_embarked_units` AND from `PlanetPopPool` / `ShipOriginCohort` + `PlanetNode.population` via exact `PERSONS_PER_POP` telescoping!

---

## 3. Four Original Wild Factions Architecture (`crates/sc-core/src/v2/wild_factions.rs`)

### 3.1 Spawning & Territory Bounds (100-Year Balance Guardrails)
- On standard maps (`systems >= 40`), at genesis (or Year 3 wake-up so Years 1–3 starter colonization & tutorials stay clean!), each of the **4 Wild Factions** claims **`1` deterministic uninhabited/outer-rim enclave system** far from all 7 empire capitals (`>= 3` hops from any capital!):
  1. `ironfang_holds` (**铁牙孢子战帮**) -> outer `asteroid`/`arid` system (`scrap_stock`, `battle_frenzy_bp`, cap `1` active raid fleet of `6–14` scrap ships + `1` enclave defense garrison of `IronfangMob`/`SlagLobber`/`Juggernaut`).
  2. `starweave_court` (**织星古舟遗裔**) -> outer nebula/edge system (`ark_population`, cap `1` sleek stealth-cruiser escort/ambush fleet of `4–8` ships + `StarweaveBlade`/`VoidStrand`/`CrystalGuard`).
  3. `silicant_concord` (**硅枢铸炉修会**) -> outer `molten`/`barren` system (`forge_ore_reserve`, `relic_vault_count`, cap `1` heavy siege fleet of `4–8` cruisers + `SilicantCyberGuard`/`AnvilWalker`/`SearAdept`).
  4. `inversewake_covenant` (**裂隙熵蚀战团**) -> outer anomaly rift (`rift_energy`, planetary `corruption_bp` map across unhappy worlds `happiness_bp < 5_000`, cap `1` rift raider fleet of `5–10` ships + `InverseHushZealot`/`RiftStalker`/`BoneGuard`).
- **Strict Non-Domination & Non-Resurrection Rules**:
  - Every wild faction uses **non-human zero-crew fleets** (`crew_nominal=0`, `crew_min=0`, `0` entries in `ship_cohorts`, `is_non_human_wild_owner` helper shared with `void_swarm` so `space_city.rs` & `boarding_combat.rs` never panic or mix human cohorts!).
  - Strict negative feedback caps: `Ironfang` decays scrap via idle infighting (`-8%/mo`); `Starweave` refuses suicidal wars if predicted losses > 25% of `ark_population`; `Silicant` only builds from real enclave ore yield; `Inversewake` consumes `corruption_bp` to spawn raids (with `180d` per-planet cooldown) and NEVER self-amplifies infinitely!
  - If human empires launch a concerted crusade and wipe out a wild faction's enclave + fleet + garrison, that faction genuinely becomes **`Purged / Exiled`** (no cheap infinite respawns!) and drops a rich salvage/relic bounty.

### 3.2 Dynamic Interactions (`SeatCommand::InteractWildFaction` & `SeatCommand::PurgeRiftCorruption`)
Every interaction is 100% SFC conserved via `AccountId::WildEnclave(faction_id)` (or direct `Polity -> Households` / `Corp -> Market` settlement):
- **`trade_or_charter`**:
  - With `starweave_court`: pay `450 Cr` to purchase **Deep-Space Star-Charts** (surveys 4 unexplored systems) OR **Hire Escort Strike** against an active enemy/Void Swarm!
  - With `silicant_concord`: pay `550 Cr` for **Relic Forge Exchange** (`+180` progress points to active R&D frontiers + `+450 bp` material characterization for host MegaCorp, OR recruit a `SilicantAnvilWalker` / `SilicantCyberGuard` mercenary detachment!).
  - With `ironfang_holds`: pay `350 Cr` **Danegeld / Redirect Tribute** (buys 36-month raid immunity & redirects Ironfang raiders toward your rival!).
  - With `inversewake_covenant`: no lawful treaty; empires use **`PurgeRiftCorruption`** (`220 Cr` Inquisition sweep on a planet -> `-3,500 bp` corruption + `+600 bp` stability) or launch **Crusade**!
- **`post_bounty_crusade`**: Declare open crusade against a wild faction's enclave (`Polity` fights its fleet & invades its enclave surface using ground armies -> capturing enclave yields alloy/superconductor salvage + relic tech boost + eliminates raids!).
- **Void Bio-Swarm Coexistence**: Wild factions are hostile to `void_swarm` too (`Ironfang` loves brawling bio-horrors, `Starweave` & `Silicant` defend their enclaves; `void_swarm` wreckage does NOT grant infinite Ironfang scrap, and `Inversewake` cannot corrupt soulless Swarm hives).

---

## 4. Bundled Fixes for 100-Year Stability

1. **Adaptive 3-Act Void Bio-Swarm Director (`void_swarm.rs` + `v2_rules.lua`)**:
   - Externalize `void_swarm_target_share_bp` (default `3_800`, i.e. 38% of galaxy systems) and `void_swarm_max_waves` (default `12`) into `V2RulesConfig` (`v2_rules.lua`).
   - While `current_swarm_share_bp < target_share_bp && weakness_intel_bp < 6_500`: boost wave `scale_bp` smoothly up to `4_750` and active ship cap to `125` so Act 1 reliably conquers **~30–45% of the galaxy** across random seeds!
   - Once `current_swarm_share_bp >= target_share_bp` OR `weakness_intel_bp >= 6_500`: smoothly taper wave `scale_bp` down to `3_900` and raise biomass cost by `+40%`, letting mobilized `2.00×` Thermal coalition fleets hold the line and steadily push back to `Purged`!
2. **Solvent MegaCorp Receivership Auto-Exit (`vic3_economy.rs` + `engine.rs`)**:
   - Track `healthy_months_in_receivership` (or check right after `banking::recover_month` in `engine.rs`): once `wages_payable == 0 && bank_overdue == 0 && cash_closing >= active_fixed` (1 month of fixed opex instead of 2×, checked AFTER `banking::recover_month` clears overdue loans!), cleanly exit `receivership_active = false`.

---

## 5. New Authoritative `SeatCommand`s & Co-Evolution Plan

1. `ConfigureGroundDoctrine { training_rigor, env_kit, paladin_lineage }` (`Seat::Lord`)
2. `RecruitGroundRegiment { planet_id, unit_kind, count_k }` (`Seat::Lord`) — for `GenePaladin`, `count_k = 1` drafts `1,000` candidates producing `100` elites (`900` returned to reserve on completion).
3. `EmbarkGroundForces { planet_id, ship_id, unit_kind, heads }` (`Seat::Lord`)
4. `LaunchPlanetaryInvasion { planet_id, attacker_fleet_id }` (`Seat::Lord`)
5. `InteractWildFaction { faction_id, action, target_polity_id }` (`Seat::Lord` / `Seat::Corp` for Relic Forge Exchange)
6. `PurgeRiftCorruption { planet_id }` (`Seat::Lord`)

All 6 commands registered in `SeatCommand::schema_catalog()`, projected via `SeatView` (`military.ground_forces`, `military.active_ground_campaigns`, `wild_factions`), rendered in `sc-cli/src/render.rs`, and rendered in `web/js/lord_ui.js` + new zero-math `web/js/ground_wild_ui.js` via `morphHtml`!
