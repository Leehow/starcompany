# Party A Blind First-Principles Design Draft: Ground & Boarding Warfare, Multi-Unit Corps & Original Wild Factions

## 1. Core Architectural Philosophy

To keep StarCompany's slow-tempo grand-strategy identity, `0 mCr` SFC conservation, `0 persons` `OriginCohort` conservation, and `< 15ms/day` 100-year multi-civ speed intact, Ground/Boarding Warfare and Wild Factions must be built as **two cleanly decoupled, orthogonal pure-integer modules**:

1. **`ground_warfare.rs` (Unified Multi-Branch Army, Planetary Invasion & Shipboard Boarding Combat Kernel)**:
   - One single pure-integer combat matrix (`UnitArchetype` × `CombatTheater` × `CounterTriangle`) powers **both** planetary surface campaigns AND shipboard corridor boarding (`boarding_combat.rs`)!
   - **Zero population conservation breakage**: Human empires maintain a planetary garrison/regiment ledger (`PlanetGarrisonBook`) whose soldiers are drawn strictly from `PlanetPopPool::naval_reserve_persons` (keeping `total_persons()` 100% conserved, deducting casualties back to `PlanetNode.population` via exact `PERSONS_PER_POP = 100_000` lockstep!), AND shipboard embarked armies map directly onto `ShipCohortRole::Marine` cohorts tagged with the fleet/polity's **Active Branch Mix (`ForceCompositionBp`)** or explicit regiment detachment (`ShipEmbarkedUnits`) whose sum equals the ship's `Marine` cohort headcount!
   - That way `verify_all_ship_cohorts_conserved()` remains 100% invariant with **zero schema breakage** for existing boarding/cohort code!

2. **`wild_factions.rs` (Four Original Deep-Space Wild Factions)**:
   - Each of the 4 wild factions is an **independent non-SFC frontier ecosystem entity** (like `void_swarm`, `crew_nominal = 0` on alien hulls, zero `External` credit creation, interacting with human polities via **real SFC-conserved trades/bounties/tribute** where every credit moves strictly between real human `Polity` / `Corp` / `Households` / faction treasury accounts, OR resource/relic bartering!).
   - Each wild faction owns `1–2` deterministic outer/mid-rim enclave systems (never stealing capital hubs), maintains modest self-bounded raiding/defense fleets (strictly capped so they enrich the galaxy across 100 years without wiping out human empires in Year 10!), fields **signature ground/boarding units**, and offers asymmetric diplomatic/military hooks (**Bounty Crusade**, **Mercenary/Trade Charter**, **Relic Tech Exchange**, **Anti-Corruption Inquisition**).

---

## 2. Human Multi-Branch Unit Roster, Custom Training & Augmentation

### 2.1 Six Distinct Human Military Branches (`GroundUnitBranch`)

All regular branches recruit in `1k` (`1,000` persons) increments; **Gene-Forged Aegis Paladins** recruit in `100`-head Chapters (`100` augmented elites require **`2,000` raw candidates** entering brutal multi-year selection/gene-forging — `1,900` wash out cleanly back into `naval_reserve_persons` as veteran NCOs/auxiliaries so **0 persons vanish** — and consume high-tier `superconductors` + `alloys` + `rare_gas` + `360–540` days of Forge-Monastery training!).

| Branch (`GroundUnitBranch`) | Original Chinese Title | Manpower Unit & Train Time | Equipment BOM / Upkeep | Primary Combat Role |
|---|---|---|---|---|
| `LineInfantry` | **行星防卫步兵师** | `1k` / `30d` | Cheap (`alloys` light, low Cr) | Backbone garrison & occupation holder; cheap mass absorption, strong in urban defense |
| `VoidBreacher` | **真空破舱突击队** | `1k` / `75d` | Medium (`composites`, `alloys`) | Shipboard corridor boarding & zero-G/vacuum/subterranean bunker clearing specialists |
| `MechanizedArmor` | **重型履带/反重力装甲旅** | `1k` crew / `120d` | Heavy (`alloys`, `armor_plate`, `energy`) | Open-field shock, crushes infantry & suppresses elite squads in open plains/deserts; terrible in tight corridors & alpine/subterranean |
| `SiegeArtillery` | **轨道支援与重炮兵团** | `1k` crew / `110d` | Heavy (`alloys`, `rare_gas`, `energy`) | Shatters entrenched bunkers, heavy walkers & massed hordes; vulnerable to fast flankers/infiltrators & unusable in ship corridors |
| `ExoHazmatRanger` | **极端环境外骨骼游骑兵** | `1k` / `95d` | Medium-High (`composites`, `superconductors`) | Extreme cold (`GlacialIce`/`tundra`), scorching (`VolcanicRift`/`molten`), subterranean caves & toxic zones; counters artillery & ambushers |
| `GeneAegisPaladin` | **星穹基因铸甲禁卫** *(Super-Soldier)* | `100` elites (`1k` reserve slot or `100` cohort) / `420d` | Extreme (`superconductors`, `armor_plate`, `rare_gas`, `45 Cr/100/mo`) | **1 elite = ~28–35 regular soldiers** in close combat & shipboard boarding! Immune to morale/entropy corruption shock; devastating spearhead in shipboard citadels, underground fortresses, and crisis defense; **cannot hold huge planets alone** (tiny occupation footprint, brutal replacement cost, countered by concentrated `SiegeArtillery` + `MechanizedArmor` open-field killboxes) |

### 2.2 Doctrine & Augmentation Customization (`UnitDoctrineConfig`)
Rather than bloated per-soldier RPG inventories, each Polity configures **one customizable Military Doctrine & Gene-Augmentation Program** (`SeatCommand::ConfigureGroundDoctrine`):
- **Training Rigor** (`Standard` / `Hardened` / `Crucible`: trades training time +35%/+80% and Cr upkeep for `+15% / +32%` combat power & morale);
- **Environmental Kit Focus** (`Balanced` / `CryoThermal` / `SubterraneanSiege` / `ZeroGBoarding`: shifts `+22%` adaptability to chosen theater at `-8%` penalty elsewhere);
- **Super-Soldier Gene-Line Focus** (`BoardingVanguard` +30% corridor & citadel / `RelicSlayer` +25% vs wild monsters & Swarm / `IronBastion` +30% planetary defense & corruption immunity).

---

## 3. Environment / Theater Adaptability Matrix (`CombatTheater`)

Mapped **deterministically** from existing `PlanetNode.planet_class` + `PlanetSurfaceProfile` dominant `SurfaceTerrainKind` AND `boarding_combat.rs` deck type:

| `CombatTheater` | Source Mapping | Favored Units (`1.20x–1.45x`) | Penalized Units (`0.40x–0.75x`) |
|---|---|---|---|
| `ShipCorridorZeroG` | Shipboard `boarding_combat.rs` (`Honeycomb` / `Citadel` / depressurized decks) | `VoidBreacher` (`1.40x`), `GeneAegisPaladin` (`1.45x`), `SiliconForgeSkitarii` (`1.25x`) | `MechanizedArmor` (`0.35x`, cannot deploy tanks in corridors!), `SiegeArtillery` (`0.25x`) |
| `UrbanMetropolis` | High-pop `continental` / `ocean` / capital worlds | `LineInfantry` (`1.20x` defender), `VoidBreacher` (`1.25x`), `GeneAegisPaladin` (`1.30x`) | `MechanizedArmor` (`0.75x`), `SiegeArtillery` (`0.90x`, high collateral) |
| `OpenPlainsArid` | `savanna`, `FertilePlains`, `AridDesert` | `MechanizedArmor` (`1.40x`), `SiegeArtillery` (`1.30x`), `StarWeaveWraiths` (`1.25x`) | `VoidBreacher` (`0.80x`) |
| `ExtremeCold` | `tundra`, `frozen`, `GlacialIce`, `PolarFrigid` | `ExoHazmatRanger` (`1.40x`), `GeneAegisPaladin` (`1.25x`), `ForgeAutomata` (`1.20x`) | `LineInfantry` (`0.68x`), `ScrapSporeBoyz` (`0.72x`) |
| `ExtremeHeatVolcanic` | `molten`, `VolcanicRift`, `arid` scorching | `ExoHazmatRanger` (`1.35x`), `ForgeAutomata` (`1.40x`), `GeneAegisPaladin` (`1.25x`) | `LineInfantry` (`0.65x`), `MechanizedArmor` (`0.80x`, heat sink drag) |
| `SubterraneanCavern` | `alpine`, `HighlandMesa`, deep fortified bunkers, `asteroid` tunnels | `VoidBreacher` (`1.30x`), `ExoHazmatRanger` (`1.35x`), `GeneAegisPaladin` (`1.35x`), `ScrapSporeDiggers` (`1.25x`) | `MechanizedArmor` (`0.45x`), `SiegeArtillery` (`0.55x`) |
| `VacuumToxicHazard` | `barren`, `asteroid`, `ToxicHaze`, depressurized `OpenMegaBay` | `VoidBreacher` (`1.35x`), `ExoHazmatRanger` (`1.35x`), `ForgeAutomata` (`1.45x`), `GeneAegisPaladin` (`1.35x`) | `LineInfantry` (`0.45x` — unsealed suits!), `ScrapSporeBoyz` (`0.65x`) |

---

## 4. Non-Transitive Unit Counter Matrix (Pure Integer `bp`)

Each battle round evaluates pairwise weighted matchups (`att_branch` vs `def_branch`):
- `LineInfantry` holds ground cheaply & screens `SiegeArtillery` against raiders (`1.15x` vs `ExoHazmatRanger` infiltrators in urban), loses hard to `MechanizedArmor` (`0.60x`) and `GeneAegisPaladin` (`0.45x`).
- `MechanizedArmor` crushes `LineInfantry` (`1.55x`) & `VoidBreacher` in open field (`1.35x`), loses to `SiegeArtillery` (`0.65x`) and gets ambushed by `ExoHazmatRanger` in rough/subterranean/extreme terrain (`0.70x`).
- `SiegeArtillery` devastates `MechanizedArmor` (`1.50x`), heavy wild walkers (`1.45x`), and even suppresses `GeneAegisPaladin` squads (`1.35x` in open/surface bombardment!), but gets butchered by `ExoHazmatRanger` flankers (`0.60x`) and `StarWeaveShadowBlades` (`0.50x`).
- `VoidBreacher` excels in close-quarters breaching against entrenched `LineInfantry` (`1.35x`) & `SiegeArtillery` (`1.40x`) inside ships/bunkers, loses to `GeneAegisPaladin` (`0.65x`) and open-field `MechanizedArmor` (`0.65x`).
- `ExoHazmatRanger` hunts `SiegeArtillery` (`1.45x`) & dominates extreme biomes (`Cold/Heat/Subterranean/Toxic`), loses straight stand-up brawls against `GeneAegisPaladin` (`0.70x`) & `VoidBreacher` in tight corridors (`0.80x`).
- `GeneAegisPaladin` obliterates `LineInfantry` (`2.10x`), `VoidBreacher` (`1.50x`), `ScrapSporeBoyz` (`1.75x`), and `RiftCultists` (`1.80x`, immune to entropy morale shock!), **but** takes punishing losses against combined `SiegeArtillery` (`0.72x` efficiency) + `MechanizedArmor` / `ForgeSiegeWalkers` (`0.75x`) in open surface battles, AND has a tiny headcount (`100` elites take 10× slower to pacify a 400M-pop planet without `LineInfantry` occupation backing!).

---

## 5. Planetary Ground Invasion Integration (Non-Disruptive Hook)

To upgrade planetary warfare without breaking existing 100-year AI conquest/warscore balance:
- Every operational planet automatically holds a deterministic **Home Defense Garrison** (derived from `PlanetPopPool` + local fortress level + player/AI trained units!).
- When a hostile fleet destroys a system's starbase (`starbase_hp == 0`), **instead of instant zero-cost occupation on fortified/populated capitals**, an active **`PlanetaryInvasionCampaign`** begins (orbital blockade + daily landing waves from embarked ship `Marine` units vs planetary defenders across the planet's real `CombatTheater`!).
- Lightly defended frontier outposts (`garrison_strength == 0`) fall in 1–3 days; heavily garrisoned core worlds require real landed armies (or sustained orbital softening + `VoidBreacher`/`GeneAegisPaladin` assault), making ground army composition & biome specialization genuinely decisive in wars!
- **Crucial Safety Invariant**: All ground casualties deduct strictly from the exact owning `PlanetPopPool` (defenders from local `naval_reserve_persons` / garrison pool, attackers from embarked `ShipOriginCohort` `Marine` cohorts), preserving `0 persons` drift at all times!

---

## 6. Four Original Wild Factions (`wild_factions.rs`) — 100% In-Universe StarCompany Lore

| Archetype | Original Chinese Name (`id`) | Home Habitat & Space Behavior | Signature Ground / Boarding Units (Unique Mechanics) | Interactions with Empires & MegaCorps |
|---|---|---|---|---|
| **1. Scrap-Spore Marauders** | **铁牙孢子战帮** (`ironfang_clans`) | `1–2` outer frontier `asteroid`/`arid` scrap-hulks; builds ramshackle high-HP kinetic/boarding hulks; **Waaagh-like Battle Momentum (`battle_frenzy_bp`)**: grows stronger when raiding & fighting, infights & decays when idle! | • **铁牙裂颅猛士** (`ScrapSporeBrawler`): huge numbers, cheap bio-scrap mass, +35% boarding frenzy, weak in `ExtremeCold` & vs `SiegeArtillery`<br>• **废铁钉甲巨兽** (`ScrapJuggernaut`): heavy scrap exosuit, crushes `LineInfantry`, weak vs `ExoHazmatRanger` & `SiegeArtillery` | Raids unguarded border depots & freighters; **Bounty Purge** pays real reward from polity treasury/salvaged alloys; defeated scrap yields mineral/alloy salvage & boarding telemetry! |
| **2. Ancient Star-Weaving Exiles** | **织星古舟遗裔** (`starweave_exiles`) | `1` hidden nomadic Ark-World / outer nebula sanctuary; ultra-fast high-evasion thermal/lance sleek cruisers; **tiny precious population** (strictly capped, hates pointless attrition) | • **织星暗影刃舞者** (`StarWeaveBladedancer`): blazing speed & ambush, obliterates `SiegeArtillery` (`1.85x`) & `LineInfantry`, fragile vs `VoidBreacher` crossfire & `ForgeAutomata`<br>• **星辉灵晶构装体** (`StarWeaveWraithguard`): elite crystal-shell construct, excels in `Vacuum`/`ShipCorridor`, tiny numbers | Mostly aloof/defensive unless borders violated; empires can **Sign Mercenary / Escort Pact** (paying real Credits into Starweave's enclosed enclave fund, spent on rare-gas/superconductors -> 100% SFC!) or **Trade Star-Charts** (`survey` reveal)! |
| **3. Zealous Cybernetic Forge-Cult** | **硅枢铸炉修会** (`forge_synod`) | `1` `molten` / `barren` / `VolcanicRift` forge-moon citadel; heavy armor + high-penetration rail/beam cruisers; obsessed with ancient relics & blind-box artifacts | • **硅枢义体护教军** (`ForgeCyberGuard`): sealed cybernetic infantry, **immune to `VacuumToxic` & `ExtremeHeat` (`1.40x`)**, steady fire discipline<br>• **圣炉重装步行机甲** (`ForgeSiegeWalker`): terrifying armored artillery-walker (`1.50x` vs infantry & `GeneAegisPaladin` in open), crippled in `ShipCorridor` (`0.40x`) | MegaCorps & Lords can **Commission Relic Forge Exchange** (trade credits/minerals for component R&D / material characterization boost or hire Forge Siege Walkers), OR launch **Crusade** to seize their forge-relics (triggers fierce retaliation)! |
| **4. Subspace Rift Entropy Cult** | **裂隙熵蚀战团** (`rift_entropy_legion`) | `1` outer anomaly rift + opportunistic **hidden cult cells** spawning on human planets with low `happiness_bp < 4500` or high `crime_bp / unrest`! Fast ambush raiders spreading subspace dread | • **熵蚀狂信徒潮** (`RiftZealotMob`): fanatical cannon fodder, inflicts `-20%` morale shock on regular `LineInfantry`, slaughtered by `VoidBreacher` & `GeneAegisPaladin`<br>• **裂隙畸变重甲卫** (`RiftWarpedChampion`): corrupted heavy shock elites, strong in `ShipCorridor` & `Urban`, **hard-countered by `GeneAegisPaladin`** (purified gene-stability immune to rift dread!) | Passively spreads **Entropy Corruption (`corruption_bp`)** on unhappy/oppressed planets (lowering stability & sparking cult uprisings); Lords can run **Inquisition Purge** (`PurgeRiftCorruption`) or crush Rift Warbands to cleanse space! |

---

## 7. Open Questions & Design Risks to Stress-Test with Codex
1. How do we prevent **Planetary Ground Invasions** from stalling 100-year AI wars forever when AI fleets show up without enough embarked ground troops (orbital bombardment softening vs mandatory landing force)?
2. How should **Gene-Forged Super-Soldier** headcount (`100` elites vs `1,000` `MILITARY_PERSON_QUANTUM`) reconcile with `PlanetPopPool` & `ShipOriginCohort` with ZERO integer rounding drift?
3. How should the 4 Wild Factions balance **liveliness vs early-game fairness** (e.g., dormant/contained during Years 1–4, active frontier skirmishing Years 5–100, cooperating or opportunistically exploiting the Void Bio-Swarm crisis)?
4. How do we integrate the **Adaptive Swarm Director** (for the 35–50% Act 1 galaxy sweep without Lanchester cliff) and **Receivership Auto-Exit** cleanly alongside Wild Factions?
