# 00 Context Pack (v2) — StarCompany V2 Three-Layer Architecture Refactor (JSON Data + Lua Strategy/Orchestration + Rust Pure Execution Kernel)

## 1. Problem Statement & Target Scenario

StarCompany V2 (`crates/sc-core/src/v2/`) has grown into a **178,316-LOC** grand-strategy + megacorp industrial simulation across 64 Rust files. Currently, the separation of responsibilities between **Data (JSON)**, **Scripting (Lua)**, and **Execution Engine (Rust)** is badly broken in TWO opposite directions:

1. **Data/Parameters are hardcoded in Rust OR misplaced in Lua**:
   - Legacy V1 has `crates/sc-data` + `data/*.json` (13 JSON files using `f64` floats), which **V2 does not use at all**.
   - V2 uses `scripts/rules/v2_rules.lua` (~55 scalar knobs) and `scripts/ai/v2_ai.lua` (~16 weights) merely as static config tables parsed via 550 lines of manual `mlua` glue in `crates/sc-script/src/v2.rs`.
   - Meanwhile, the vast majority of entity catalogs, stat tables, recipes, ship grids/modules/alien hulls, 21 ground/boarding unit specs & biome matrices, 4 wild factions, Void Bio-Swarm castes & 3-act curves, R&D frontiers/vendors, and crisis pacing parameters are hardcoded directly as Rust `const` values and `match` arms.
2. **Lua is severely underutilized while high-churn policy/AI/orchestration logic is trapped inside Rust**:
   - Currently, V2 Lua executes ONLY `scripts/events/v2_events.lua` (5 tiny narrative events — and not even wired into `sc-core` benchmarks!).
   - Meanwhile, **tens of thousands of lines of frequently tweaked, debugged, and mod-worthy policy/decision/scoring/orchestration code** that runs ONLY on **low-frequency monthly or discrete event boundaries** (NEVER inside hot daily loops!) is compiled into Rust, forcing slow `--release` recompiles for every balance/AI/pacing tweak and blocking behavior mods:
     - Monthly Sovereign Geopolitical & Domestic AI (`ai_sovereign_game.rs`, 5,746 LOC): war declarations, peace/truce, anti-hegemon coalitions, tax/tariff tuning, fief vs governor selection, parliament bills & whip strategy, crisis mobilization.
     - Monthly MegaCorp Strategic AI (`ai_corp_game.rs`, 5,202 LOC): PRM+ doctrine selection, R&D frontier focus allocation, patent licensing/pricing, shipyard expansion, bid markups.
     - Monthly Admiralty Bid Scoring & Prototype Pitch Evaluation (`ship_pitch.rs`, 6,108 LOC) + Peacetime Dual-Use Mode Recommendation (`peacetime_ops.rs`, 1,631 LOC).
     - Monthly Crisis Director, Wild Faction Diplomacy/Crusade Target Selection & Recurring Void Bio-Swarm Pacing/Strain Orchestration (`crisis_budget.rs`, `wild_factions.rs` 4,521 LOC, `void_swarm.rs` 2,432 LOC).
     - Narrative, Mystery & Political Trigger Orchestration: Blind-Box anomaly/sample events (`blind_box.rs`, 3,027 LOC), Voyager charter evaluation & deep-space encounters (`voyagers.rs`, 7,646 LOC), Rebellion/Petition/Grievance triggers (`rebellion_regime.rs`, 5,883 LOC), Vassal/Governor monthly investment AI (`planetary.rs::run_vassal_and_governor_planet_ai`).

### Target Three-Layer Vision (Strict Single-Responsibility, Zero Overlap, Zero Duplication)
Refactor StarCompany V2 into three cleanly separated, non-overlapping layers:
- **Layer 1 — JSON (`data/v2/` + `mods/*/data/`)**: **100% of static parameters, entity catalogs, stat tables, curves, recipes, and text templates**. Pure declarative integer data, zero executable logic, composable multi-mod field-level patching, JSON Schema validation.
- **Layer 2 — Lua (`scripts/v2/` + `mods/*/scripts/`)**: **All high-churn, frequently tuned/debugged, moddable policy, strategic AI scoring, crisis director scheduling, and narrative/event orchestration logic** at **monthly / discrete event boundaries**. Strictly reads compiled JSON parameters + read-only world fact snapshots (ZERO duplicated constants in Lua!), and returns strictly typed deterministic intents (`SeatCommand` / `DirectorIntent` / `EventEffect`) validated and committed by Rust.
- **Layer 3 — Rust (`crates/sc-core/src/v2/`)**: **Pure deterministic execution kernel** — daily simulation ticks, Rayon parallel physics/market/combat/boarding solvers, double-entry SFC `Ledger`, natural-person `OriginCohort` accounting, star-map BFS/occupation derivation, authoritative command execution, SQLite persistence, and `SeatView` projection.

---

## 2. Measured Baseline & Environment Constraints

### Workspace & Codebase Facts
- **Workspace crates (`Cargo.toml`)**: `sc-data`, `sc-core`, `sc-script` (`mlua 0.10` vendored Lua 5.4), `sc-storage` (`rusqlite`), `sc-app`, `sc-server` (`axum` + WebSocket), `sc-cli`.
- **Current Crate Dependency Direction**: `sc-script` currently depends on `sc-core`; `sc-core` has ZERO dependency on `mlua`. `sc-core` is invoked by `sc-server`, `sc-cli`, unit tests (312 tests), and headless benchmarks (`two_century_7civ_swarm_bench.rs` running 100–400 years!).
- **Observed Daily vs Monthly Tick Structure (`crates/sc-core/src/v2/engine.rs:2865-3030`)**:
  - Daily hot path (`step_day_v2` runs 36,000 times per 100y, 144,000 times per 400y): fleet movement, orbital/space combat, ground invasions, 3D multi-deck boarding, daily market clearing, workshops/shipyards, daily tactical AI reactor (`ai::react_daily`, `ground_warfare::step_ai_daily_ground_invasions`), banking, daily void-swarm/wild movement.
  - Monthly boundary (`day % 30 == 0`, runs ONLY 1,200 times per 100y, 4,800 times per 400y): science/patents settlement, concessions, peacetime ops, logistics/finance, planetary economy, governance, taxes/dividends, vassal/governor planet AI, admiralty modernization (`ship_pitch`), voyagers, regional shipyards, rebellion/parliament, void swarm monthly, ground monthly, wild factions monthly, `ai::plan_month_ai` (Rayon parallel across 7 polities + 7 corps!), blind-box AI redemptions.
- **Performance Baseline**:
  - 100-year (`36,000`-day) 7-civ × 7-MegaCorp benchmark on Apple M1 Max: **`166.74s` wall clock** (`P50 = 2.90ms`, `P95 = 5.07ms`, `P99 = 58.43ms`).
  - Target 400-year (`144,000`-day) benchmark must remain fast (`P95 <= 12ms`), meaning **ZERO Lua calls inside daily ticks** and **bounded, low-overhead monthly Lua calls** (e.g., `<= 15–25ms` total Lua time per monthly boundary across all polities/corps/directors!).
- **Existing Lua Sandbox (`crates/sc-script/src/v2.rs`)**:
  - Disables `os`, `io`, `debug`, `dofile`, `loadfile`, `package`, `math.random`, `math.randomseed`.
  - Injects deterministic `spairs(t)` helper.
  - Currently re-reads `.lua` files from disk on every `evaluate_v2_month_events` call (inefficient — should pre-compile/cache chunks and reload only on explicit hot-reload!).
- **Single Authoritative Interface & Persistence**:
  - All gameplay mutations execute via `SeatCommand` -> `RoomActor` -> SQLite (`WorldV2` snapshot + `v2_cmd_log`) -> `SeatView` -> Web UI (`web/js/`, 21+ JS modules, ZERO JS gameplay math) + `sc-cli`.

---

## 3. Hard Requirements & Explicit Non-Goals

### Hard Requirements (Non-Negotiable Invariants)
1. **Strict 3-Layer Zero-Overlap Boundary (No Mixing, No Duplication)**:
   - Every balance number, cost, stat, threshold, recipe, or table lives in **JSON ONLY** (single source of truth). Lua scripts read parameters from an injected read-only `DATA` / `cfg` handle and NEVER hardcode duplicated balance tables.
   - Lua owns **policy, scoring, target selection, crisis/event/narrative orchestration, and AI strategic decisions** at monthly/discrete boundaries — NEVER raw ledger mutation, NEVER daily hot-loop combat/market/boarding math, and NEVER static config storage (retire `v2_rules.lua` & `v2_ai.lua` into JSON!).
   - Rust owns **deterministic state execution, physics/combat/economy kernels, conservation invariants, validation, and data compilation** — NEVER hardcoded balance numbers or sprawling monthly heuristic if/else forests.
2. **100% Pure-Integer Deterministic Simulation (Across Rust, JSON AND Lua!)**:
   - ZERO `f32`/`f64` in Rust sim logic or JSON parameters (strict integer-only JSON AST gate rejecting floats!).
   - **Lua Determinism Hardening**: Lua 5.4 uses 64-bit signed integers (`math.type(x) == "integer"`) and `//` floor division, BUT Lua `/` produces floats! The Lua sandbox & host boundary MUST enforce integer-only outputs, deterministic iteration (`spairs`, ban/override unordered `pairs`!), deterministic Rust-supplied integer RNG (`ctx.rng_u64(tag)`), bounded instruction/memory budgets (prevent infinite loops in mods!), and bit-exact replay determinism across runs and machines (including headless 400-year benchmarks!).
3. **100% SFC Money Conservation (`0 mCr` External drift) & Natural-Person Conservation (`0 persons` drift)**:
   - Lua NEVER mutates `WorldV2`, `Ledger`, or `PlanetPopPool` directly. Lua can ONLY return typed `SeatCommand`s or bounded `KernelIntent`s (`EmitEvent`, `LaunchWildCrusade`, `ScheduleSwarmCycle`, `ApplyValidatedSupplyShock`, etc.) that pass through Rust's authoritative conservation-checked transaction layer.
4. **First-Class Modding Across BOTH Data (JSON) AND Behavior (Lua)**:
   - Layered mod stack (`data/v2/` + `scripts/v2/` + ordered `mods/<id>/` containing optional `data/`, `patches/`, `scripts/`, `locales/`).
   - Composable JSON patching (field-level deep merge on stable IDs, conflict diagnostics, fail-closed foreign-key/range validation) + clean Lua hook/strategy override model (e.g., replacing a polity AI strategy, adding new events/anomalies/blind-box chains, overriding crisis director pacing, or customizing corporate PRM+ scoring without editing base files!).
5. **Save Provenance, Replay Determinism & Atomic Hot-Reload**:
   - SQLite snapshots NEVER bloat with static JSON catalogs or Lua source code; store compact manifest + canonical fingerprints covering BOTH **compiled JSON data** AND **loaded Lua script bundle**!
   - `v2_cmd_log` replay remains bit-exact even across live hot-reloads of tuning JSON or Lua AI/event scripts.
   - Hot-reload cleanly separates safe live reload (tuning JSON + stateless Lua scripts at day/month boundary) vs structural changes requiring a new room.
6. **Headless Parity (Server, CLI, Unit Tests & 400-Year Benchmark)**:
   - Headless benchmarks (`two_century_7civ_swarm_bench`) and `cargo test --release --workspace` (312+ tests) MUST execute the EXACT same Rust + JSON + Lua stack (not a separate Rust-only fork that drifts from live `sc-server`!).
7. **Incremental Zero-Big-Bang Migration**:
   - Must migrate domain-by-domain while keeping all 312+ tests green at every step and unblocking the 400-year recurring crisis benchmark smoothly.

### Explicit Non-Goals
- Do NOT put Lua inside daily hot loops (`step_day_v2` combat rounds, boarding ticks, market clearing, fleet hop movement).
- Do NOT allow Lua mods arbitrary filesystem/network/OS access or direct raw mutation of Rust structs.
- Do NOT write a custom bytecode VM or Turing-complete formula language inside JSON (that's what Lua is for!).
- Do NOT build a GUI mod editor yet (deliver human-readable JSON + exported JSON Schemas + clean Lua EmmyLua/LuaLS type stubs `types.lua` for VS Code autocomplete!).

---

## 4. Required Deliverables from Each Designer

Please produce an independent, first-principles architectural design covering ALL 6 sections:
1. **核心论点与三层边界宪法（Rust vs Lua vs JSON）**：
   - 给出一张**逐模块归属矩阵**（针对本仓库 64 个 Rust 模块和现有 Lua 文件，明确哪些迁 JSON、哪些迁 Lua、哪些留 Rust，以及为什么绝不混用/重复写）；
   - 明确给出“何时放 JSON、何时放 Lua、何时留 Rust”的三条硬判定准则与明确拒绝做的事。
2. **整体架构与跨 Crate 模块契约**：
   - Workspace 依赖图（如何解决 `sc-core`、`sc-v2-data`、`sc-script` 的无环依赖，使 `sc-server`、`sc-cli`、单测、400 年压测跑同一套三层引擎）、目录布局、编译期/加载期/月结期/日结期四阶段数据流图、精确 Rust Trait / Struct 与 Lua Host API 契约（含 `DATA` 只读注入与返回 `Intent/Command` 契约）。
3. **核心机制、确定性与守恒不变量**：
   - JSON 编译/多层 Mod 合并/外键校验/密集表设计；
   - **Lua 确定性沙箱与高性能宿主设计**：如何做到月结 `<= 15-25ms`（预编译 chunk、只读 userdata/零整树拷贝快照 vs 懒加载查询 API、禁浮点/禁无序 `pairs`、指令计数 gas 熔断、Rayon 并发安全方案——如多 VM 池 vs 确定性主线程月度调用）；
   - **Lua Mod 扩展模型**（策略注册表 / 钩子优先级 / 冲突诊断，如何让 Mod 新增事件、覆写某类 AI 或自定义危机导演而不互相踩踏）；
   - **双层指纹（JSON + Lua）、SQLite 归档与热重载原子切换协议**。
4. **关键风险、边界陷阱与逃生舱**：
   - 至少 7 个针对 178k 行仓库的真实工程暗坑（含：Lua 除法 `/` 隐式浮点破坏确定性、Lua 读取大世界状态时的序列化/表构建性能雪崩、Rayon 多线程与 `!Send` Lua VM 冲突、Lua 脚本热重载破坏 `v2_cmd_log` 确定性回放、Mod 脚本死循环或内存泄漏拖垮服务器、JSON 与 Lua 跨层引用失效、存量 312 单测与默认值历史分叉）及精确逃生舱。
5. **关键设计分叉点与待拍板决策**：
   - 列出 3–5 个最需要用户或最终评审拍板的架构权衡（如：Lua 沙箱如何读世界——“惰性只读 UserData 句柄” vs “精简月度 DTO 快照”；月度 AI 是否用多 Lua VM 并发 vs 单 VM 顺序确定性调用；哪些 AI 留在 Rust 做高速底层寻路/战术反应，哪些迁到 Lua 做高层战略评分）。
6. **MVP 优先的分阶段渐进迁移路线与可量化验收门禁**：
   - Phase 0 / 1 / 2 / 3 拆分，每阶段保证 312+ 单测全绿、可独立合入、并明确 400 年动态危机如何在最早阶段直接以 JSON+Lua 原生形态落地。
