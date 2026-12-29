---
trigger: always_on
description: "Mandatory StarCompany development & 3-layer architecture rules: strict JSON/Lua/Rust separation, room-data threading (zero silent official_base fallbacks), zero dead/duplicate Lua scripts, single-interface co-evolution, and hot-reload override tests."
---

# StarCompany Development & 3-Layer Architecture Standards

Every gameplay mechanic, parameter, formula, or UI/CLI feature MUST obey these engineering boundaries.

## 1. Strict 3-Layer Split (JSON → Lua → Rust)

- **Layer 1 — Static Data (`data/v2/**/*.json`)**: Store ALL gameplay numbers, catalogs, tables, weights, curves, matrices, pricing coefficients, thresholds, and UI/tutorial definitions in pure-integer JSON validated by `parse_strict_integer_json` (`sc-v2-data`). Keep Rust `.rs` files free of hardcoded gameplay balance tables.
- **Layer 2 — Rules, Formulas & Strategy (`scripts/v2/**/*.lua`)**: Author ALL tunable gameplay formulas, pricing/quote rules, combat/siege/intel modifiers, maintenance rationing, shipbuilding revisions/refits, procedural physics, crisis directors, and monthly/command AI strategies in pure-integer deterministic Lua 5.4.7 (`sc-v2-lua`, zero floats, zero `pairs`, zero `OP_SETUPVAL`).
  - **Daily hot path (`DailyLuaCalls == 0`)**: Author daily curves and rule tables in auto-loaded `scripts/v2/formulas/baked_*.lua` (`build_baked_rules`) and `FormulaExprDag` LUTs so `sc-v2-lua` bakes them once at startup / `lua-reload` into `BakedLutBank`.
  - **Monthly, command, quote, preview & AI path**: Invoke the active Lua bundle directly via `PolicyHost` / `eval_world_lua_policy` / `eval_data_lua_policy` — maintain one authoritative formula in Lua rather than parallel Rust duplicates.
- **Layer 3 — Deterministic Engine Kernel (`crates/sc-core/src/v2/`)**: Restrict Rust to deterministic state containers (`BTreeMap` / `BTreeSet`, `Milli(i64)` / `i128` / `bp`), double-entry SFC ledger & `OriginCohort` conservation, unified `daily_pool` scheduling, graph/BFS/3D-grid/Q30-fitting operators, LUT/baked-rule execution, `SeatView` privacy projection, and SQLite/HTTP/WS protocols.
- **Bundle Rebuild Trigger**: Whenever editing `data/v2/` or `scripts/v2/`, run `touch crates/sc-v2-data/build.rs` so the embedded base bundle recompiles before testing.

## 2. Active Room-Bundle Threading & Script Hygiene

- **Thread Active Room Data Everywhere**: Pass `&CompiledV2Data` (`world.data()`) and `Option<&BakedLutBank>` (`world.try_luts()`) through every simulation, preview (`sc-server` `RoomManager::preview_context`), projection, and command path so Mods and live `lua-reload` take effect everywhere.
- **Zero New Static-Base Bypasses**: Do not introduce `CompiledV2Data::official_base_static()` or `official_base_luts()` calls in production simulation, projection, or server preview code. When editing legacy files that still contain static-base fallback wrappers, migrate touched call sites to explicit room data.
- **Zero Orphan or Duplicate Lua Scripts**: Every `.lua` file under `scripts/v2/` (other than `types.lua` and auto-loaded `formulas/baked_*.lua`) MUST be actively called by production Rust code. When refactoring a Lua function into a new module or batched entry point, delete the superseded function immediately so two divergent copies never coexist.

## 3. Single Authoritative Interface Co-Evolution

Web UI (`web/js/`) and Headless CLI (`crates/sc-cli`) are two transports over one authoritative Rust contract — update all applicable layers in the same change:

1. **Command & Schema**: Add/update `SeatCommand`, `SeatCommand::kind_name()`, `SeatCommand::schema_catalog()`, and the exhaustiveness test in `crates/sc-core/src/v2/types.rs`.
2. **Authoritative Execution**: Mutate state inside `crates/sc-core/src/v2/` via `RoomActor::execute_seat_command()` (`crates/sc-server/src/room.rs`), persisting to SQLite and scoping `【CLI同步】` notices strictly to the acting seat.
3. **Projection & Headless Parity**: Expose decision-relevant fields and IDs in both `SeatView` (`crates/sc-core/src/v2/projection.rs` + `diff_seat_views`) and `crates/sc-cli/src/render.rs`.
4. **Zero-Math Web UI**: Render strictly from `SeatView` in `web/js/` using `morphHtml` (zero `innerHTML` chamber flicker, `decoding="sync"` on chamber art, zero JS gameplay math, in-universe copy only).

## 4. Mandatory Hot-Reload Override Proof

Every newly added or migrated gameplay rule/formula MUST ship with an automated unit test that mutates the target JSON/Lua bundle in memory and asserts the runtime simulation output changes immediately without recompiling Rust.
