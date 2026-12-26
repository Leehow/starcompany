# Stage 0 Context Pack: StarCompany Multi-Deck 3D Ship Architecture, Surface/External/Internal Separation, Micro-Gravity Constraints, Per-Compartment Combat Damage & Visual-First Immersive Blueprint UI

## 1. Problem Statement & Target Player Experience

StarCompany is a slow-tempo, grand-strategy + chartered MegaCorp shipbuilding simulation (`Rust + Axum + SQLite + Lua 5.4 + Vanilla ES Modules`). The player plays either as a **Space Lord** (imperial statecraft, fleet warfare, procurement, boarding & peacetime capital ops) or a **Chartered MegaCorp** (unified R&D, modular shipbuilding, prototyping, JIT supply, patent ecosystem, aftermarket SLA maintenance).

The current macro-block ship designer (`crates/sc-core/src/v2/ship_blocks.rs` + `web/js/corp_lego_ui.js`) already decoupled `HullShell` (5 load-bearing bay types) from `FitOut` (16 swappable interior modules) on a flat `2×3 / 3×3 / 4×3 / 5×3+DeepCore` grid (`6 / 9 / 12 / 16` cells). However, playtesting revealed **five structural and experiential gaps** that the user wants elevated into a flagship, deeply engaging shipbuilding and battle-damage experience:

1. **Flat conflation of Hull Surface, External Mounts, and Internal Compartments**:
   - Currently, armor, shields, weapons, shuttle bays, reactors, radiators, cargo bays, and habitats are all crammed into one flat cell grid.
   - The user wants a crisp **three-domain physical separation**:
     - **Hull Surface Layer（模块表面）**: Armor plating (kinetic/thermal/composite/deflection), shield emitter arrays, stealth/ECM skins, micrometeoroid shields — mounted directly onto **vacuum-exposed outer hull surfaces**. **Larger ships naturally have larger exposed surface area and power headroom, allowing proportionally more surface protection modules.** Middle/enclosed interior layers CANNOT mount surface modules.
     - **External Hardpoints / Outriggers（模块外部）**: Primary turrets, spinal mounts, missile pods, point-defense clusters, external small-craft/shuttle/drone docking racks, external radiator fins, sensor booms — mounted ONLY on **vacuum-exposed exterior hardpoints** (never on enclosed interior decks), creating genuine geometric/armor trade-offs (cutting apertures weakens local skin coverage or uses exterior hardpoint slots).
     - **Fixed Internal Structural Compartments（内部不可移动功能舱） + Swappable Interior Fit-Out（停港可换内饰）**:
       - Once laid down at the shipyard, structural/heavy-engineering internal compartments are **fixed in position**: Open Mega Bays（大仓）, Honeycomb Cell Decks（蜂窝格仓）, Propulsion/Engine Rooms（动力室）, Thermal/Cooling Chambers（散热室）, Energy Core / Power Pools（能量池/聚变堆井）, Command Citadel Wells, Ammunition Magazines, etc.
       - Crucially, **space bays** (Open Mega Bays & Honeycomb Cell Decks) preserve StarCompany's signature mechanic: their physical skeleton is immutable once launched, while their **interior Fit-Out** (cargo racks, commercial promenade, arms/component workshop, marine barracks, civilian habitat city, bio-lab, fire-control supercomputer, etc.) remains rapidly swappable in port (`RefitShipInteriorFitOut`, non-keel rolling-zone refits, peacetime dual-use ops).
2. **True Multi-Deck 3D Layering by Ship Scale（按船体大小分层）**:
   - Different hull scales have different numbers of stacked vertical decks (e.g., Small = shallowest, Medium = multi-deck, Capital = upper/mid/lower decks, Titan = deep multi-deck megacity).
   - Players inspect and assemble **deck by deck**, clearly seeing which cells/edges are **exposed to space** (top deck roof, bottom deck belly, outer port/starboard/bow/stern hull flanks) versus **strictly enclosed interior/middle deck cells** (where armor plates, shields, external turrets, and external small-craft racks are physically forbidden!).
3. **Richer Assembly Physics Including Mass-Induced Micro-Gravity Gradient（组装乐趣与质量-引力梯度约束）**:
   - Huge ships carry tens of millions to billions of tons of mass (`Small` months, `Medium` years with tens of thousands of crew/residents, `Capital` 10–20 years with 100k–500k people, `Titan` centuries with 1.5M–5M+ people).
   - Beyond longitudinal thrust bending/shear and thermal/power budgets, the user wants **richer spatial engineering puzzles**, explicitly highlighting **mass-driven gravity / apparent-gravity differences across compartments** (self-gravity / tidal gradient near ultra-dense energy cores & armored vaults, axial thrust apparent-g along the stern-to-bow axis, centrifugal/outer-deck vs zero-g/micro-g bay zoning, center-of-mass / moment-of-inertia balance, conduit routing & ammo cook-off risk) — designed so assembly feels like a **fun 3D LEGO spatial puzzle**, NOT tedious spreadsheet arithmetic!
4. **Per-Compartment & Per-Module Functional Combat Damage（逐舱格 × 逐部件功能性战损）**:
   - Current combat tracks 5 aggregate `DamageRegion` percentages (`ThrusterNozzles`, `WeaponMounts`, `PointDefenseAirlocks`, `ThermalPowerTrunk`, `CommandBridgeSensors`) plus a flat `installed_parts` condition list.
   - The user wants hits to resolve through physical layers (**Surface shields/armor → External mounts → Penetrating specific decks & individual compartments/parts**), where damaging specific compartments causes **immediate, distinct, legible tactical & strategic effects**:
     - **Propulsion / Engine Room damaged** → sublight speed, strategic hop speed & evasion drop (asymmetric thrust penalty; severe damage immobilizes/blocks retreat);
     - **Weapon Bay / Ammo Magazine damaged** → **direct loss of onboard ordnance/ammo reserves**, weapon offline, and potential sympathetic ammo cook-off to adjacent cells;
     - **Energy Pool / Reactor Core damaged** → sharp power brownout forcing shield/weapon throttling;
     - **Thermal / Cooling Chamber or External Radiator damaged** → waste heat spike slashing weapon sustained duty cycle;
     - **Habitat / Barracks / MegaBay damaged** → local depressurization, casualties (strictly preserving `OriginCohort` 100% person conservation), cargo/shuttle loss, and boarding breach entry points;
     - While remaining cleanly interoperable with existing 5-region aiming (`TargetRegionDoctrine`), `LimpHome` crippled-hull retreat, corridor-level marine boarding (`boarding_combat.rs`), and Duane reliability / destroyed-part maintenance fee stop (`InstalledPartCondition`).
5. **Visual-First, Image-Rich, Low-Text Immersive Blueprint UI（沉浸式高图像、极少文字的直观蓝图界面）**:
   - Current `corp_lego_ui.js` draws schematic wireframe SVG boxes crowded with Chinese labels and multi-card metric blocks.
   - The user explicitly asks for:
     - **Per-deck architectural blueprint artwork as the deck canvas backdrop** (illustrated top-down ship-deck schematics — either AI-generated raster artwork via our local `image-generator` / Nano Banana pipeline, crisp procedural vector/canvas art, or a hybrid!)
     - **Each compartment/surface/external module displays an evocative visual tile image right in its cell/slot** (rather than walls of text!)
     - **Minimal text, maximum visual signifiers**: show ONLY the essential live numbers/status gauges directly on the workspace; fold detailed formulas, exhaustive breakdowns, and secondary rules into clean collapsible drawers/popovers/tooltips; a new player should **understand how to assemble a ship at a glance without reading a manual**.

---

## 2. Measured Baseline & Verified Codebase Constraints

- **Workspace**: `/Users/haoli/leehow/code2/star` (Apple M1 Max, macOS, Rust stable `--release`, `CARGO_TARGET_DIR=<repo>/target`).
- **Existing Codebase Architecture (Verified)**:
  - `crates/sc-core/src/v2/ship_blocks.rs` (6,708 lines): `BlockChassisTier` (`Small`/`Medium`/`Capital`/`Titan`), `MacroBlockLayout`, `MacroBlockPlacement`, `HullShellKind` (5), `FitOutKind` (16), `KeelMaterialTier` (3), pure-integer `StructuralGraph` stress solver, vacuum kinematics, 3-scenario valuation, `synthesize_preset_layout`, `preview_ship_interior_refit`, `evaluate_macro_block_layout`.
  - `crates/sc-core/src/v2/regional_combat.rs` (3,747 lines): `DamageRegion` (5), `TargetRegionDoctrine`, directional ballistic occlusion, `ShipRegionalDamageState`, `LimpHome`, portless starvation collapse, component malfunction/destruction hooks (`InstalledPartCondition`).
  - `crates/sc-core/src/v2/boarding_combat.rs` (4,000+ lines): cell-to-cell marine boarding corridor graph derived from `MacroBlockLayout`, breach/depressurization rules, ship capture & reverse engineering.
  - `crates/sc-core/src/v2/ai_corp_game.rs` (5,100+ lines): `PRM+` non-transitive ship designer AI that synthesizes valid `MacroBlockLayout`s across 7 MegaCorps over 100-year simulations.
  - `crates/sc-core/src/v2/types.rs`, `projection.rs`, `space_city.rs`, `ship_cohorts.rs`, `patent_ecosystem.rs`, `corp_science.rs`: `ShipInstance` (holds `block_layout`, `space_city`, `regional_damage`, `installed_parts`, `cohorts`), `SeatCommand` single authoritative schema, `SeatView` seat-isolated JSON projection.
  - `crates/sc-server/src/room.rs` & `main.rs`: HTTP read-only preview endpoints (`POST /api/v2/ship_layout.preview`, `POST /api/v2/ship_refit.preview`, `POST /api/v2/order.quote`) + WebSocket live `Patch` broadcast.
  - `crates/sc-cli/src/render.rs`: Headless Agent CLI rendering `SeatView` in full decision parity with Web UI.
  - `web/js/`: 22 zero-build Vanilla ES modules (`corp_lego_ui.js`, `ship_cutaway_tabs_ui.js`, `dom_morph.js`, `corp_v2_ui.js`, `lord_ui.js`, `ground_wild_ui.js`, etc.); `web/assets/` already stores `.jpg` illustrations (~135–370 KB each, 25 files total). We also have an in-environment `image-generator` (Nano Banana) capability for producing custom static deck blueprints and compartment tile illustrations offline and committing optimized `.webp`/`.png`/`.jpg` assets under `web/assets/`.
- **Measured Performance Baseline**:
  - 100-year (36,000-day) 7-civ × 7-MegaCorp + Void Bio-Swarm benchmark currently completes in **~3.7 minutes** (`P50 ≈ 4.9ms/day`, `P95 ≈ 6.5ms/day`, 278/278 workspace unit/integration tests passing).
  - **Hard performance budget**: New multi-deck layout evaluation & per-compartment combat damage MUST keep 100-year benchmark regression bounded (target `< 15%` overhead, zero full-world clones, zero per-day recomputation of static layouts — cache evaluated geometry/stats on `BlueprintV2`/`ShipInstance` and only recompute on layout/refit/damage events!).

---

## 3. Hard Requirements & Explicit Non-Goals

### Hard Requirements (Non-Negotiable Invariants)
1. **100% Pure-Integer Deterministic Rust Core**: `Milli(i64)` / `i64` / `i128` / `bp` / `isqrt` + `BTreeMap` / `BTreeSet` ONLY inside `crates/sc-core/src/v2/` — ZERO `f32`/`f64`, ZERO `HashMap`/`HashSet`.
2. **Zero JS Gameplay Math**: Every constraint check, gravity gradient, center-of-mass, armor/shield thickness, hardpoint occlusion, ammo/power/heat impact, cost, quote, and auto-fix recommendation is calculated exclusively in Rust (`POST /api/v2/ship_layout.preview`, `POST /api/v2/ship_refit.preview`, and `SeatView`). Frontend JS only renders visual layers and dispatches `SeatCommand`s via `morphHtml`.
3. **Single Authoritative Interface & Backward Compatibility**:
   - All gameplay actions remain in `SeatCommand` (`sc-cli` & Web UI co-evolve identically).
   - Existing SQLite saves and legacy flat `MacroBlockLayout` structs MUST deserialize and auto-upgrade cleanly (`#[serde(default)]` + deterministic migration to multi-deck representation) without breaking the 278 existing tests or AI shipbuilders.
   - `world.ledger.verify_invariants()` (0 mCr drift) and `OriginCohort` (0 natural-person drift) MUST remain 100% conserved even under compartment destruction, depressurization, and ammo cook-off.
4. **Scale-Rewarding Physics ("Bigger Breaks Constraints")**: Larger hulls MUST continue to earn superior efficiency/survivability/profit-per-berth-day (more surface area for armor/shields, deeper protected core decks, square-cube volume & Lawson fusion breakthroughs, heavy armor deflection).
5. **100% Original StarCompany Copy**: Zero references to external game/IP titles anywhere in UI, assets, code, or docs.

### Explicit Non-Goals
- Do NOT introduce a 3D WebGL/Three.js real-time renderer or heavy frontend build toolchain (no webpack/npm bundler — keep zero-build Vanilla ES modules + SVG/HTML/Canvas + static raster assets).
- Do NOT require 100+ micro-cells per ship (keep deck cell counts tactile, readable, and fun to assemble like LEGO — avoid spreadsheet-like tedium).
- Do NOT turn combat into a manual real-time tactical RTS minigame; combat remains strategic/auto-resolved daily with clear fleet doctrine, aiming orders, and vivid per-deck/per-compartment damage visibility & consequences.
- Do NOT break in-port non-keel rolling-zone interior refits (`FitOut` swaps on space bays) or peacetime dual-use capital operations.

---

## 4. Required Deliverables from Each Designer (Stage 1 Blind Draft)

Produce a concrete, deeply engineered, ready-to-implement design covering all 6 mandatory sections:
1. **核心论点与边界裁剪**：最锋利的玩法/物理/视觉洞见 + 明确拒绝做什么以防止复杂度与操作爆炸。
2. **整体架构与模块契约**：
   - 3D 多层甲板拓扑（各尺度船壳层数、每层网格尺寸、外露面/外挂点/封闭内舱精确几何判定规则）；
   - 三层解耦数据模型（表面 `SurfaceMount` × 外部 `ExternalMount` × 内部固定功能舱 `FixedCompartment` / 空间骨架 `SpaceBay` × 可换内饰 `FitOut`）与既有 `MacroBlockLayout` / `ShipInstance` / `SeatCommand` / `SeatView` / `sc-cli` 的精确演进契约与旧存档兼容策略；
   - **沉浸式视觉蓝图 UI 架构**：每一层工程蓝图底图 + 舱格/表面/外挂模块居中贴图（明确哪些用 AI 预生成静态贴图、哪些用程序化 SVG/Canvas 动态叠加）、少文字多图像的视觉语言、一层到多层切换与操作心流（让玩家 3 秒看懂怎么装）、折叠冗余信息的具体信息层级。
3. **核心算法、物理约束与逐舱战损不变量**：
   - 纯整数固定点（`i128` / `bp` / `isqrt`）物理约束公式：含**质量驱动的舱位微重力/表观重力梯度**、重心/转动惯量偏置、3D 跨层龙骨剪切应力、表面开孔率与装甲完整性权衡、管线（供能/排热/供弹）拓扑与殉爆连锁、以及“一键自动诊断与 3 选 1 破局修复”算法；
   - **逐层穿透 × 逐舱格 × 逐部件战斗损伤状态机**：护盾 → 表面装甲 → 外部挂件 → 特定甲板特定舱格穿透路径；每类舱室损伤的具体数值后果（动力室减速/失衡、武器舱/弹药库损弹药与殉爆、能量池断电降载、散热室过热降占空比、大舱/居住舱失压与跳帮破口、与 `OriginCohort` 人口守恒及 `InstalledPartCondition` 维保停费的精确耦合）；
   - AI 造船师（`ai_corp_game.rs`）如何在多层三域下高效确定性拼船且保住 100 年压测性能预算。
4. **关键风险、边界陷阱与逃生舱**：至少 5 个具体失效场景（含性能劣化、美术贴图与热区错位、AI 拼不出合法多层船、战损雪崩秒杀大船破坏 `LimpHome` 体验、UI 切换层数导致认知迷航等）及精确缓解/回退方案。
5. **待进一步核验或需拍板的开放问题**：列出 3–5 个最关键的设计权衡点供合并与红队审查拍板。
6. **MVP 优先的分阶段落地路线与可量化验收指标**：Phase 0/1/2/3 及每阶段的硬验收门禁（含单测、压测性能、美术资产清单与 `ego-browser` 视觉体验门禁）。
