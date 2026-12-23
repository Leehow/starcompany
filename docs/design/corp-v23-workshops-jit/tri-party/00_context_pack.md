# Context Pack: StarCompany V2.3 Company-Side Architecture (Multi-Component Workshops, Scaled Final Assembly Yards, Bespoke-Capital vs Mass-Small Lifecycle, Non-Dominant Role Trade-offs & JIT No-Hoarding Procurement)

## 1. Problem Statement & Target User Vision

In `StarCompany` V2 (an asymmetric two-player grand-strategy × industrial-tycoon game: Space Lord `Seat::Lord` × Chartered Monopoly MegaCorp `Seat::Corp`), the Company side currently has:
- Physics Laws (`Magnetoplasma`, `FusionEnergetics`, `RadiativeThermo`, `Electrodynamics`), Materials Science (`Superalloy`, `Nanocomposite`, `Superconductor`, `MetamaterialArmor`), Component Prototypes → Test-Stand Bench Testing → Iteration → Certification → Patents (`crates/sc-core/src/v2/corp_science.rs`).
- 6 `ComponentCategory` variants (`Thruster`, `Reactor`, `Radiator`, `Weapon`, `Avionics`, `Payload`) and 4 generic workshops (`foundry`, `synthetics`, `cleanroom`, `subsystem_line`) plus one flat `shipyard_bays: u32` pool (`crates/sc-core/src/v2/corp_industry.rs`).
- Manual `MarketTrade` buy/sell and `QueueFactory` material/part stockpiling into HQ warehouses.

The designer (user) has issued **five clear structural mandates** to evolve the Company into its definitive form:
1. **Rich Modular Ship Anatomy (Component-Driven Ships)**: Ships must be composed of distinct component domains—explicitly including **Engines/Propulsion**, **Reactors/Power**, **Hull Shell / Outer Armor & Structural Frame**, **Functional Cabins / Compartments** (crew quarters/life-support, cargo bays, ore processing bays, colonization cryopods, damage-control/command modules), **Control Systems / Avionics** (fire-control, automated crew-reduction, EW/sensor suites), **Thermal/Radiator Systems**, and **Weapons**—with each component engineered through the existing Physics-Law & Materials-Science prototype → test-stand → iteration → certification → patent loop.
2. **Dedicated Per-Category Component Workshops (with Distinct UI Artwork) + Size-Scaled Final Assembly Yards**:
   - Different component types must have their own dedicated specialized **Component Workshops** (each represented visually with bespoke UI artwork in the Company frontend, and configurable as production lines!).
   - **Final Assembly Yards (最终组装厂)** must be separated by **Ship Size Scale** (e.g., Small Hull Slipway vs Medium Orbital Drydock vs Capital/Giant Megadock), rather than a single flat `shipyard_bays` counter where a tiny Corvette and a giant Battleship share identical generic bays.
3. **Continuous Tech Iteration → Mass-Produced Small Ships vs. Bespoke One-Off Medium & Capital Ships**:
   - Technology (Physics Laws, Materials, Component Revisions) is continuously iterating.
   - Medium ships (`Destroyer`, `Cruiser`, `Colony`) and Capital/Giant ships (`Battleship`) must take **substantially longer to build** (months, not days).
   - Therefore, in normal gameplay: **only Small ships (`Corvette`, `Mining`, `Freighter`) are mass-produced in standardized series** (benefiting from series production lines & learning curves); **Medium and Capital ships in a fleet naturally differ ship-by-ship** because technology has moved on between keels (e.g., Battleship #1 laid down in 2201 vs Battleship #2 laid down in 2203 mount different generations of engines, shells, control systems, and weapons, and reflect distinct historical blocks/one-off specs!).
4. **Strict Anti-Dominant-Meta ("No Single Best Combination — Only Purpose-Built Trade-offs")**:
   - There must be **NO universally dominant "best" ship/component combination**. Every design axis (propulsion, hull shell, cabins, control systems, weapons, manufacturing process, production line setup) must present orthogonal mission-role trade-offs (e.g. maneuverability vs endurance, kinetic armor vs laser resistance vs stealth/agility, railgun penetration vs missile saturation vs laser precision vs PD screening, high automation low-crew vs power/heat/cost/vulnerability, cheap standardized small-hull swarm vs bespoke long-lead flagship).
5. **Weakened Procurement — Just-In-Time (JIT) Live-Price Ordering, Strictly NO Hoarding**:
   - The Company's gameplay focus is **Science/R&D + Ship & Component Design + Production Line Design + Shipbuilding**, NOT manual commodity trading or warehouse hoarding.
   - When the player finishes designing a ship and decides to build it, the system must **calculate the real-time live prices of all required materials and outsourced/in-house components right then, show the itemized quote for confirmation, and order JIT directly upon confirmation**.
   - **Manual speculative hoarding of raw materials or manufactured parts must NOT be allowed** (only self-mined concession ore may optionally credit into JIT orders or be liquidated).

## 2. Verified Codebase Baseline & Environment Constraints

- **Workspace**: Rust Cargo workspace (`sc-core`, `sc-data`, `sc-script`, `sc-storage`, `sc-app`, `sc-server`, `sc-cli`) + native HTML5/ESM/Canvas/SVG Web UI (`web/js/`, `web/css/`, `web/assets/`).
- **Hard Simulation & Ledger Invariants (Non-Negotiable)**:
  1. **100% pure-integer fixed-point arithmetic (`Milli(i64)` / `i64` / `i128` / basis points `bp`) in `sc-core/src/v2/`**: ZERO `f64`/`f32` in simulation state, physics, combat, or economy; ZERO `HashMap` (deterministic `BTreeMap`/`BTreeSet` only); ZERO `Uuid::new_v4()` (use `world.ids.alloc(...)`); ZERO Lua calls inside daily ticks (`step_day_v2`).
  2. **Stock-Flow Consistent (SFC) Double-Entry `Ledger` (`I1–I4`)**: `I1` zero-sum across all accounts, `I2` `ExternalTxKind` whitelist `{Genesis, TradeGate, WarBond, BondService}`, `I3` non-negative internal balances, `I4` zero balance before closing escrow accounts. `world.ledger.verify_invariants()` must pass after every command and monthly tick.
  3. **Zero-Leakage Role Privacy**: `world.rng_secret` and hidden `PhysicsLawState::true_*` / `MaterialScienceState::true_*` constants must NEVER leak to `SeatView`, AI inputs, or preview HTTP endpoints.
  4. **Single Authoritative Interface (`AGENTS.md`)**: Every gameplay command lives in `SeatCommand` (`types.rs`) with exhaustive `kind_name()`, `schema_catalog()`, and roundtrip test; both Web UI and headless `sc-cli` share `RoomActor::execute_seat_command()` and `SeatView` (`projection.rs`); ZERO gameplay/physics/pricing math in frontend JS (all previews & quotes come from Rust HTTP endpoints `/api/v2/*.preview` and `/api/v2/order.quote`).
  5. **Lord-Side Bilateral Coupling & Existing Tests**: Must stay seamlessly compatible with Space Lord V2 (`0a7d1dc` + `9a6bba3`): 10-commodity domestic/international markets (`minerals`, `energy`, `food`, `rare_gas`, `alloys`, `consumer_goods`, `luxury_goods`, `composites`, `superconductors`, `armor_plate`), per-commodity fine tariffs & hard import/export embargoes, 72h State RFQs (with `min_armor`, `min_firepower`, `min_delta_v`, `max_crew_nominal`, `deadline_day`, `price_cap`), Noble House shipyard deals, Naval combat (`military.rs`: `armor`, `firepower`, `penetration`, `max_hp`, `accel`, `delta_v`, `screen_bonus`, `weapon_doctrine`, `reliability_bp`), Mining Concessions, and `120`-month headless AI stability (`cargo test --workspace` must stay fast and 100% passing).
  6. **Bespoke Visual Assets**: We can generate cohesive dark industrial sci-fi key-art images (`web/assets/*.jpg`) natively via our image-generator tool for every Component Workshop and every Size-Scaled Final Assembly Yard.

## 3. Hard Requirements & Explicit Non-Goals

### Hard Requirements
- Clean, non-bloated taxonomy of **Component Categories**, **Component Workshops** (with distinct visual identity & production-line configuration), and **3-Tier Scaled Final Assembly Yards** (Small / Medium / Capital) with realistic build-time scaling that makes small ships naturally series-mass-produced and medium/capital ships naturally bespoke ship-by-ship iterations.
- Explicit **Multi-Axis Anti-Dominant-Meta Physics & Combat Coupling** (including how Hull Shell, Cabins, Control Systems, Engines, Reactors, Thermal, and Weapons create genuine orthogonal mission trade-offs in `military.rs` combat & `contracts.rs` RFQs, NOT just a single scalar power score).
- Airtight **JIT Live-Quoted Order & Anti-Hoarding Model** (including how tariffs, embargoes, smuggling, blockades, concessions, wartime requisitions, and production line make-vs-buy work cleanly without warehouse hoarding).
- Seamless **Individual Ship Provenance / Bespoke Class Lineage** for medium & capital hulls (`Block I / II / III` or individual hull commissioning specs + mid-era tech refresh without breaking fleet management or RFQ bidding).
- Clean **Headless `sc-cli` & Web UI Co-Evolution** (avoiding click fatigue while maximizing creative engineering & production-line strategy).

### Explicit Non-Goals
- Do NOT introduce floating-point physics or real-time 3D spatial collision meshes.
- Do NOT turn the Company into a spreadsheet warehouse-logistics simulator (no manual commodity speculation, no per-item warehouse transfer micro-tedium).
- Do NOT break Space Lord gameplay, bilateral Charter, or 10-commodity tariff/embargo feedback loops.

## 4. Required Deliverables from Each Designer

1. **核心论点与边界裁剪**：最锋利的系统/机制洞见 + 明确拒绝做什么以防止系统臃肿失控。
2. **整体架构与模块契约**：ASCII/Mermaid 结构图、组件分类×专精车间×三级总装厂映射表、数据流/控制流、`SeatCommand` / HTTP Quote API / `SeatView` / `sc-cli` 精确边界。
3. **核心算法、数据结构与正确性不变量**：
   - 7 大组件类型与物理/战斗/经济多维帕累托权衡矩阵（证明不存在单一“最优配装”）；
   - 小船量产 vs 中/巨型舰“一舰一型”工期曲线、产线模式（专精流水线 vs 柔性定制工坊）与舰船血统/改型机制；
   - 按单即时核价（JIT Quote）与禁囤货账本守恒规则（含关税/禁运/封锁/矿权自产抵扣/战时征用托管）。
4. **关键风险、边界陷阱与逃生舱**：至少 5 个具体失效场景（如巨型舰工期太长导致军购必违约、玩家无力建造巨型总装厂卡死、产线配置过繁导致操作疲劳、禁囤后矿权与货船沦为摆设、单一属性堆叠击穿反最优解设计）及精确缓解方案。
5. **待核验的关键设计权衡问题**：列出 3–5 个最需要双模型对撞拍板的边界问题。
6. **MVP 优先的分阶段落地路线与可量化验收指标**：Phase 1/2/3（代码模块、美术资产清单、自动化测试与 `sc-cli` + 浏览器实机验收门禁）。
