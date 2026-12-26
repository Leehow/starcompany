# Context Pack: Frequent Multi-Deck Boarding with External Reinforcements, Mandatory Ground Conquest & Four-Faction Wild Invasions

## 1. Problem Statement & Target Scenario

StarCompany is a slow-tempo, deterministic asymmetric grand-strategy & shipbuilding simulation (7 human empires × 7 chartered MegaCorps × 100 star systems, `1 day/tick`, `30 days/month`, `360 days/year`, benchmarked across `100 years / 36,000 days`).

Three interlocking warfare systems currently fall short of the game's core design vision, verified directly from our latest commit (`fdad1ae`) and 100-year benchmark run:

1. **Multi-Deck Capital/Titan Ships Are Built to Survive Gunfire, Yet Shipboard Boarding Is Rare, Shallow & Isolated**:
   - Medium ships hold `10k–48k` people, Capital ships hold `150k–500k` people, and Titans hold `1.6M–5M+` people across 1–4 3D decks (`6 / 18 / 36 / 60` cells) with distinct **Hull Surface** (`SurfaceMountKind`), **External Hardpoints** (`ExternalMountKind`), and **Internal Compartments** (`EngineRoom`, `EnergyPool`, `ThermalChamber`, `OrdnanceMagazine`, `CitadelBridge`, `ServiceTrunk`, `SpaceBay`).
   - Because giant warships are intentionally very hard to vaporize outright via gunfire (armor ricochet `armor > pen × 3`, multi-deck penetration, `LimpHome`), **shipboard boarding warfare must be a frequent, decisive primary pillar of fleet combat**—not a rare afterthought.
   - Currently (`crates/sc-core/src/v2/boarding_combat.rs`):
     - Boarding still runs on the legacy 2D `MacroBlockLayout` instead of the new 3D `MultiDeckLayout` / `ship_deck_states`.
     - Neither attacker nor defender has distinct **external offense/defense** (shuttle waves, breach pods, exterior hull cuts, `ExternalCraftDockRack` / `AssaultShuttleHangar` launch vs outer `PointDefenseArray` screening & exterior counter-fire) and **internal offense/defense** schemes (blast-door chokepoints, compartment depressurization/venting leveraging the `vacuum_sealed` troop gate, citadel/engine/reactor holdouts, shock-breach vs methodical clear).
     - There is **NO live external ship reinforcement mechanism** during ongoing shipboard combat: while a multi-day battle rages across decks inside a dreadnought, neither side can call friendly/allied ships in the same system (or newly arriving relief fleets) to launch fresh boarding waves or counter-boarding relief troops into the contested ship.
     - AI boarding (`plan_tactical_ai_boarding_launches`) explicitly skips all non-civilized polities (`!is_non_civilized_polity`), so Wild Factions never board human ships and human AI never boards Wild Faction ships.

2. **Planetary Ground Armies Exist on Paper, Yet 100 Years Produced `CompletedPlanetaryInvasions = 0`**:
   - `crates/sc-core/src/v2/ground_warfare.rs` already implements 19 branches (7 human including `GenePaladin`, 12 wild/swarm) × 6 planetary theaters + independent `vacuum_toxic` survival gate + finite frontage (`6..=40`).
   - In our 100-year benchmark (`fdad1ae`), AI empires recruited and embarked real troops (`StandingHeads = 57,000`, `EmbarkedMarineSlices = 8,700`, `GenePaladins = 1,700`), **yet `CompletedPlanetaryInvasions = 0` and `WildFactions purges = 0`**.
   - Root cause verified in code:
     - `crates/sc-core/src/v2/military.rs:4250-4252` sets `sys.occupied_by = Some(att_pid)` **immediately when `starbase_hp == 0`**, allowing empires to conquer/annex systems purely via naval gunfire without ever landing ground armies.
     - `plan_ai_ground_warfare_commands` only runs monthly and passively checks if an idle fleet with embarked troops happens to be parked over an already-unprotected enemy planet—AI fleets leave immediately after destroying the starbase, and AI never orchestrates dedicated amphibious invasion task forces or Wild Enclave crusades.

3. **Four Wild Deep-Space Factions Are Tiny Passive 6–10 Ship Camps While Only the Void Bio-Swarm Acts as a True Invasion Threat**:
   - `crates/sc-core/src/v2/wild_factions.rs` implements 4 original in-universe deep-space factions (awakening at Year 3, strictly zero external IP names):
     1. **`ironfang_holds` (铁牙孢子战帮)** — scrap/spore brutal warband (battle momentum, idle infighting `-8%/mo`, redirect tribute).
     2. **`starweave_court` (织星古舟遗裔)** — finite precious `ark_souls` (zero free growth), hyper-fast elusive raiders, star-chart & escort contracts.
     3. **`silicant_concord` (硅枢铸炉修会)** — vacuum/hazard-immune cyber-forge cult, relic tech exchange.
     4. **`inversewake_covenant` (裂隙熵蚀战团)** — planetary entropy corruption & fear aura (countered by `GenePaladin` & inquisitorial purge).
   - Measured 100-year reality (`fdad1ae`):
     - Hard-capped at `6–10` ships total (`Ironfang: 10`, `Inversewake: 8`, `Starweave: 6`, `Silicant: 6`).
     - `Starweave` and `Silicant` **never launch offensive actions** (`raids = 0`).
     - `Ironfang` and `Inversewake` only send tiny 18-month border skirmishes (`12` & `21` raids) that auto-peace and **never invade or conquer planets**; by Year 100 both had `ships = 0`, `purges = 0`.
     - Meanwhile `void_swarm.rs` launched 7 waves / `161` brood ships, seized `19/100` systems, devoured `2` planets, and drove 481 months of galactic coalition warfare until `Purged` at Y090. Players perceive the galaxy as having "only one real invasion threat (Void Swarm)".

---

## 2. Measured Baseline & Environment Constraints

- **Hardware / Runtime Baseline (Apple M1 Max, commit `fdad1ae`)**:
  - Workspace tests: `284 passed, 0 failed` (`cargo test --release --workspace`).
  - 100-year (`36,000` days) 7-civ × 7-MegaCorp + Void Swarm benchmark: `387.7s` wall-clock, daily tick `P50 = 5.52ms`, `P95 = 9.69ms`, `P99 = 176.1ms` (monthly ticks).
  - Conservation baseline: `Post-Genesis External Money Drift = 0 mCr`, `Human OriginCohort Drift = 0 persons`.
  - Galaxy scale: `100` systems, `7` human empires + up to `~10` splinter/rebel polities, `7` MegaCorps, `4` Wild Factions, `1` Void Bio-Swarm.
- **Verified Multi-Deck 3D Ship Architecture (`crates/sc-core/src/v2/ship/`)**:
  - `MultiDeckLayout` & `ShipDeckRuntimeState` live in `world.assets.blueprint_deck_layouts` and `world.assets.ship_deck_states` (with `LegacyTopologyV1` fallback for legacy ships).
  - Exact deck geometry (`geometry.rs`):
    - `Small`: 1 deck (`z=0`), `2×3 = 6` cells, `0` enclosed, `22` exposed `FaceId`s.
    - `Medium`: 2 decks (`z=0,1`), `3×3×2 = 18` cells, `0` enclosed, `42` exposed `FaceId`s.
    - `Capital`: 3 decks (`z=-1,0,1`), `4×3×3 = 36` cells, `2` enclosed core cells, `66` exposed `FaceId`s.
    - `Titan`: 4 decks (`z=-1,0,1,2`), `5×3×4 = 60` cells, `6` enclosed core cells, `94` exposed `FaceId`s.
  - Exact compartments (`layout.rs`): `EngineRoom { is_auxiliary_backup }`, `EnergyPool`, `ThermalChamber`, `OrdnanceMagazine`, `CitadelBridge`, `ServiceTrunk`, `SpaceBay { shell: OpenMegaBay | HoneycombCellDeck, fitout: FitOutKind, spin_grav_ring }`.
  - External hardpoints relevant to boarding: `PointDefenseArray`, `ReconPdPod`, `ExternalCraftDockRack` (plus internal `AssaultShuttleHangar`, `HeavyMarineBarracks`, `FieldHospitalBioLab`, `CivilianHabitatCity`).
  - Per-cell runtime state (`damage.rs`): `cell_hp_bp`, `bulkhead_hp_bp`, `surface_hp_bp`, `ext_mount_hp_bp`, `shield_hp_milli`, `power_gear`, `recent_hits`.
- **Verified Ground & Boarding Data Contracts**:
  - `ground_warfare.rs`: `GroundUnitKind` (19 kinds, each with `attack`, `defense`, `control`, `frontage`, `vacuum_sealed`, `entropy_immune`, `corridor_deployable`), `PlanetaryTheater` (6 theaters: `OpenPlains`, `UrbanHive`, `SubterraneanVaults`, `VolcanicExtremeHeat`, `CryoGlacier`, `ShipboardCorridor`), `resolve_front_round()` pure-integer combat kernel shared by planetary ground combat AND boarding corridors.
  - `ship_cohorts.rs`: Every human `NavalCrew`, `Marine`, `Civilian`, `Passenger`, `Prisoner` is tracked by `(origin_planet, role)` and must reconcile 100% with `PlanetPopPool::assigned_ship_persons`. Non-human wild factions (`uses_human_population = false`) do NOT touch human `PlanetPopPool`.
  - `military.rs`: `military::step_military_day` runs before `boarding_combat::step_boarding_combat_day`, which runs before `ground_warfare::step_ground_warfare_day` and `wild_factions::step_wild_factions_day` (all strictly 0-Lua daily ticks).

---

## 3. Hard Requirements & Explicit Non-Goals

### Hard Requirements (Non-Negotiable Invariants)
1. **100% Pure-Integer Deterministic Multi-Core Rust**: ZERO `HashMap`/`HashSet`, ZERO `f32`/`f64` in sim logic, ZERO Lua calls in daily ticks (`step_day_v2`), deterministic `BTreeMap`/`BTreeSet` & `DetRng`.
2. **100% Conservation (SFC + Natural Persons)**:
   - `Post-Genesis External Money Drift = 0 mCr` (`world.ledger.verify_invariants()` passes after every command & month).
   - `Human OriginCohort Drift = 0 persons` across boarding launches, mid-battle external reinforcements (both attacker & defender!), deck venting casualties, prisoner capture/rescue, and planetary ground invasions/liberation.
   - Wild Factions & Void Swarm remain strictly non-human zero-crew entities (`uses_human_population = false`) and must NEVER distort human economic metrics or break `current_civilized_galaxy_fleet_power` / `B2` human diplomacy invariants.
3. **100% Original StarCompany In-Universe Terminology**:
   - ZERO external franchise names anywhere in code, identifiers, comments visible to UI, events, or docs. Use StarCompany's own faction names (`铁牙孢子战帮`, `织星古舟遗裔`, `硅枢铸炉修会`, `裂隙熵蚀战团`, `深空噬星虫潮`, `曜髓基因禁卫`, etc.).
4. **Performance Budget**:
   - 100-year (`36,000` days) 7-civ benchmark must remain `P95 <= 12ms/day` and wall-clock `<= 7 min` (avoid O(N²) scans or full graph rebuilds every day when no active boarding/invasion exists).
5. **Single Authoritative Interface & Zero JS Math**:
   - Every new player/AI action must be a `SeatCommand` (with `kind_name`, `schema_catalog`, exhaustiveness test) projected through `SeatView` (+ `diff_seat_views`), rendered in `sc-cli`, and rendered via `morphHtml` in Web UI with visual-first low-text clarity (sharing the existing 3D multi-deck SVG cutaway where applicable!).
   - All tunable crisis timings, invasion thresholds, boarding balance constants, and AI weights must live in `V2RulesConfig` / `V2AiWeights` (`#[serde(default)]` + Lua hot-reload in `v2_rules.lua` / `v2_ai.lua`).
6. **Backward Compatibility & Coherent War Rules**:
   - Existing SQLite saves must deserialize cleanly (`#[serde(default)]`).
   - Upgrading starbase-only occupation to mandatory ground conquest must preserve deterministic behavior for uninhabited/uncolonized systems (which have no operational planet to invade) AND preserve peace-treaty/war-goal semantics without breaking existing `military.rs` invariants or stalling 100-year wars into permanent deadlocks!
7. **Balanced 100-Year Galactic Ecology (Multi-Threat Without Early Extinction)**:
   - Across 100 years, all 4 Wild Factions must be meaningfully active (real invasions/crusades/raids/uprisings/occupations matching each faction's asymmetric identity), multi-branch ground invasions must actually happen frequently (`>= 15+` completed planetary invasions in 100y), frequent multi-deck boarding + external reinforcements must visibly resolve giant-ship engagements, AND the 7 human civilizations must NOT be wiped out prematurely before Year 45 nor permanently stalled during the Void Bio-Swarm arc.

### Explicit Non-Goals
- Do NOT implement manual real-time micro-control of individual soldier squads on a 2D RTS map; players set ship/fleet **internal & external tactical doctrines**, trigger **reinforcement/relief calls** and **emergency compartment decisions** (e.g., vent/seal/counter-attack/scuttle), and let the deterministic daily kernel resolve corridor & surface combat automatically.
- Do NOT build a brand-new separate 2D ship editor; reuse the existing 3D `MultiDeckLayout` + `ship_deck_svg.js` 3-layer blueprint renderer for multi-deck boarding visualization (breach faces, deck-by-deck control, incoming external reinforcement shuttles, depressurized cells).
- Do NOT turn all 4 Wild Factions into identical copies of the Void Bio-Swarm (4 clones painting the map); each faction must preserve its distinct asymmetric invasion/expansion/counterplay identity!

---

## 4. Required Deliverables from Each Designer

Produce a complete first-principles design addressing ALL 6 required sections:
1. **核心论点与边界裁剪**：最锋利的系统整合洞见（如何把 3D 多甲板舰船、高频双向增援跳帮、强制陆军登星占领、四大非对称野生阵营大入侵统一成一个互咬的战争循环）+ 明确拒绝做什么以控制复杂度。
2. **整体架构与模块契约**：ASCII/Mermaid 架构图、精确状态机与数据流（跨越 `ship/`, `military.rs`, `boarding_combat.rs`, `ground_warfare.rs`, `wild_factions.rs`, `void_swarm.rs`, `ai.rs`, `projection.rs`, `ship_deck_svg.js`）、精确 `SeatCommand` / `SeatView` / Lua 配置字段边界。
3. **核心算法、数据结构与正确性不变量**：
   - **(A) 多甲板高频跳帮 + 内外攻防方案 + 外部友舰实时增援**：何时触发高频跳帮（为何大船难以直接打爆时跳帮成为常态）、外部接驳/近防拦截/破口 `FaceId`、内部逐层走廊战/抽真空/核心舱死守/攻防预设战术、战斗中同星系外部舰船（含新抵达援军）如何向进攻方或防守方增援接驳（含防空拦截损耗、接驳运力上限、`OriginCohort` 100% 守恒与战后归建）。
   - **(B) 制空封锁 vs 强制陆军登星占领 + AI 登陆调度**：无殖民星系 vs 有运营星球星系的占领二分法、轨道轰炸/封锁与地表登陆战役的衔接、AI 领主如何组编运兵舰队/配兵克制地形/执行登星与野生据点清剿（彻底消灭 `CompletedPlanetaryInvasions = 0` 且不致战争死锁）。
   - **(C) 四大野生阵营非对称大入侵/危机事件链 + 多危机节奏统筹**：
     - 铁牙孢子战帮（绿皮大远征 + 跳帮夺舰/抢船 + 孢子占星滚雪球与内耗抑制）
     - 裂隙熵蚀战团（星球腐化引爆地表邪教内战起义 + 裂隙远征舰队强登 + 基因禁卫反制）
     - 硅枢铸炉修会（高代际科技/富矿触发铸炉回收圣战 + 真空免疫机甲登星 + 技贸媾和或清剿夺遗物）
     - 织星古舟遗裔（限额魂火下的反霸斩首奇袭 + 高速跳帮突击旗舰/抢遗物后撤离）
     - 与深空噬星虫潮在 100 年时间轴上的错峰/并行与 Lua 可配置危机模式。
4. **关键风险、边界陷阱与逃生舱**：至少 6 个具体失效场景（例如：增援导致人口/队列错账、跳帮无限拉锯拖死舰队、强制登星导致 AI 战争永远拿不下星系、四大入侵叠加虫潮导致 Y030 人类全灭、旧存档/284 单测破坏、日跳 P95 超 12ms）及精确缓解方案。
5. **待核验的开放设计权衡**：3–5 个最需要重点博弈或压测校准的核心边界问题。
6. **MVP 优先的分阶段落地路线与可量化验收指标**：Phase 0/1/2/3 及 100 年压测硬指标门槛（包括跳帮次数、外部增援次数、行星登陆完成次数、四大阵营入侵/占星/清剿指标、0 资金/人口漂移与 P95 延迟）。
