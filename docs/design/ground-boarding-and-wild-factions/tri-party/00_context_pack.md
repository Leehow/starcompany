# Context Pack: StarCompany Ground & Boarding Warfare, Multi-Unit Corps & Original Wild Factions

## 1. Problem Statement & User Goals

Design a cohesive, deeply playable, and 100-year-simulation-stable expansion to StarCompany V2 covering two tightly coupled systems:

1. **Ground Warfare & Shipboard Boarding Multi-Unit System**:
   - Upgrade planetary invasion/defense AND shipboard corridor boarding (`boarding_combat.rs`) from a single generic `"Marine"` headcount pool into a rich **multi-branch unit roster** with distinct **design/doctrine customization, training time, economic/industrial upkeep, and combat roles** — explicitly including an **ultra-elite augmented super-soldier branch** (slow, expensive, small headcount, monstrous per-soldier combat efficiency and morale immunity, yet strictly bounded by training bottlenecks, industrial gear supply, and tactical counters).
   - **Environment / Theater Adaptability Matrix**: Every unit branch has distinct combat effectiveness across realistic theaters mapped directly onto StarCompany's existing galaxy & ship systems:
     - Shipboard tight-corridor / depressurized zero-G boarding (`OpenMegaBay`, `HoneycombCellDeck`, `ArmoredCitadelVault`),
     - Temperate / Urban Hive Metropolis (`continental`, `ocean`, `tropical`, high-pop capital worlds),
     - Extreme Cold (`tundra`, `alpine`, `frozen`, `GlacialIce`),
     - Extreme Heat / Scorching (`arid`, `savanna`, `molten`, `VolcanicRift`),
     - Subterranean / Cavern / Deep Bunker (`alpine`, `barren`, `asteroid`, `HighlandMesa`, planetary underground citadels),
     - Vacuum / Toxic / Hazardous Atmosphere (`barren`, `asteroid`, `ToxicHaze`, depressurized decks).
   - **Non-Transitive Rock-Paper-Scissors Unit Counter Matrix**: No single "strictly best" unit branch! Even ultra-elite augmented super-soldiers must have meaningful tactical/economic weaknesses (e.g., vulnerable to concentrated heavy armor/siege artillery saturation in open terrain, extreme manpower/gear attrition costs, and inability to hold vast planets alone without garrison line infantry).

2. **Four Original Wild / Independent Non-Human & Heretic Factions (Galaxy Liveliness)**:
   - Make the 100-system spiral galaxy livelier, more dangerous, and strategically richer by introducing **4 distinct original wild factions** inspired in gameplay archetypes by classic sci-fi space-opera tropes — **STRICTLY 100% original StarCompany in-universe lore and Chinese/English naming (ZERO external IP or trademarked terms!)**:
     - **Archetype 1 — Primitive Scrap-Spore Marauder Clans** *(playstyle: hyper-aggressive scrap-built raiders that grow stronger when fighting, reproduce rapidly in contested frontiers, love reckless boarding swarms, infight when idle, loot industrial stocks)*;
     - **Archetype 2 — Ancient Fleet-Borne Star-Weaving Exiles** *(playstyle: tiny, precious non-replenishing population living on sleek mobile craft-ships/webway-like hidden enclaves, blinding speed & precision ambush, glass-cannon elite strike teams, selective mercenary/diplomatic trade with empires)*;
     - **Archetype 3 — Zealous Cybernetic Forge-Cult** *(playstyle: silicon-augmented tech-monks entrenched in volcanic/barren/asteroid forge enclaves, immune to toxic/vacuum/thermal extremes, devastating heavy artillery & siege walkers, obsessed with ancient relics/blueprints, willing to trade exotic tech or wage crusade over relics)*;
     - **Archetype 4 — Subspace Rift Entropy Cult / Heretic Warbands** *(playstyle: rift-corrupted raiders & fallen cultists emerging near subspace anomalies or low-stability/oppressed worlds, corrupting planetary happiness/loyalty and shipboard morale, fielding terror shock troops and mutated heavy champions)*;
   - **Every wild faction MUST possess its own distinctive ground/boarding unit roster** (with unique biome adaptability & counter interactions) as well as recognizable fleet combat profiles and dynamic multi-way interactions with the 7 civilized empires & 7 MegaCorps (raiding, mercenary/tech-trade contracts, bounty purges, planetary corruption/subversion, and non-breaking coexistence with the mid-game Void Bio-Swarm crisis).

## 2. Hard Engineering Invariants (Non-Negotiable)

1. **100% Pure-Integer Deterministic Rust (`crates/sc-core/src/v2/`)**:
   - ZERO `f32`/`f64`, ZERO `HashMap`/`HashSet`, ZERO `Uuid::new_v4()` or wall-clock time.
   - All rates/multipliers in basis points (`bp`, `10_000 = 1.00x`), quantities in `Milli(i64)` or `i64`/`i128`, maps in `BTreeMap`/`BTreeSet`.
2. **100% Stock-Flow Consistent Ledger (`world.ledger.verify_invariants()`)**:
   - ZERO post-genesis `AccountId::External` money creation/destruction (`0 mCr` drift).
   - Wild factions either operate outside the Credit ledger (like `void_swarm` biological/barter/scrap entities, or funded strictly via real genesis/captured/traded transfers — NEVER conjuring credits out of `External`!).
3. **100% Conserved Natural Human Population (`PlanetPopPool` + `OriginCohort`)**:
   - `PERSONS_PER_POP = 100_000` (`1 POP = 100k` residents), `MILITARY_PERSON_QUANTUM = 1_000` (`1k` soldiers minimum step — EXCEPT ultra-elite augmented super-soldiers may track exact heads or `100`-head squads / `1k` manpower recruitment pool, provided `sum(ship_cohorts) == pool.assigned_ship_persons` and `PlanetNode.population` remain 100% exact with `0 persons` drift!).
   - Non-human wild faction entities (like `void_swarm`) MUST keep `crew_nominal = 0`, `crew_assigned = 0`, and ZERO entries in human `ship_cohorts` (and be immune to human Marine capture into human cohorts, or cleanly segregated from human `PlanetPopPool` conservation).
4. **Single Authoritative Interface (Web UI + `sc-cli` Co-Evolution)**:
   - Every player/AI action is a `SeatCommand` in `crates/sc-core/src/v2/types.rs` with exhaustive `schema_catalog()`.
   - Zero JS gameplay math: all combat projections, unit stats, terrain modifiers, and wild faction states are projected by Rust `SeatView` (`projection.rs`), rendered via `morphHtml` in `web/js/` and text-rendered in `crates/sc-cli/src/render.rs`.
5. **100-Year Multi-Civ Benchmark Performance & Stability**:
   - Must complete 100 years (`36,000` days) with 7 civilizations + 7 MegaCorps + 4 wild factions + mid-game Void Bio-Swarm in `< 10` minutes on Apple M1 Max (`P95 < 20ms/day`), zero panics, zero `0 mCr` / `0 persons` drift, and without wild factions accidentally wiping out all 7 empires before Year 20 OR turning into zero-impact scenery!
6. **Zero External IP Copy**:
   - Every user-visible Chinese/English name, unit title, faction name, lore blurb, and UI label MUST be 100% original StarCompany universe terminology.

## 3. Current Codebase Facts (Verified)

- `crates/sc-core/src/v2/ship_cohorts.rs`: Tracks `ShipOriginCohort { origin_planet, role: ShipCohortRole (NavalCrew, Marine, Civilian, Passenger, Prisoner), persons: i64 }`. Verified daily/monthly by `verify_all_ship_cohorts_conserved`.
- `crates/sc-core/src/v2/boarding_combat.rs`: Already implements cell-by-cell macro-grid shipboard corridor boarding (`ShipBoardingCampaign`, `OpenMegaBay` / `HoneycombCellDeck` / `ArmoredCitadelVault`, depressurization, field hospitals, capture of intact ships, prisoner ransom, reverse engineering). Currently treats all boarding troops as one undifferentiated `Marine` pool.
- `crates/sc-core/src/v2/military.rs`: Currently occupies star systems via starbase siege (`starbase_hp -> 0`, `occupied_by = Some(attacker)`), with NO dedicated planetary surface ground-invasion campaign yet! (Starbase siege + orbital bombardment currently flips `system.occupied_by` directly, whereas planetary capitals & fortified worlds lack ground armies fighting across surface biomes!)
- `crates/sc-core/src/v2/planet_surface.rs` & `galaxy_gen.rs`: Every planet already has `planet_class` (`continental`, `ocean`, `tropical`, `savanna`, `arid`, `tundra`, `alpine`, `barren`, `molten`, `frozen`, `gas_giant`, `asteroid`) AND a deterministic 12-region `PlanetSurfaceProfile` (`ClimateZone`, `SurfaceTerrainKind`, `LandformArch`).
- `crates/sc-core/src/v2/void_swarm.rs`: Existing mid-game pan-galactic crisis (`VOID_SWARM_POLITY_ID = "void_swarm"`) using a `PolityState` with `pop_pools: empty`, `crew_nominal: 0`, `ControllerKind::Ai`, permanent war, and zero credit accounts.
- `crates/sc-core/src/v2/combat_intel.rs`: Existing battle wreckage telemetry (`EnemyCombatIntel`) feeding spear-vs-shield combat multipliers and `PRM+` MegaCorp counter-blueprint synthesis.
- `crates/sc-core/src/v2/engine.rs`: Daily tick (`step_day_v2`, 0 Lua calls) + monthly settlement (`day % 30 == 0`) + `v2_rules.lua` hot-reloadable config.
