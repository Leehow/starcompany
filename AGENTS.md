# StarCompany Engineering & Agent Contract

Read this file **and** [`docs/MASTER_ARCHITECTURE_AND_AGENT_GUIDE.md`](docs/MASTER_ARCHITECTURE_AND_AGENT_GUIDE.md) (full product vision, design philosophy, pure-integer architecture, tick pipeline, module map, and Agent relay SOP) before adding features, changing mechanics, or refactoring interfaces in this repository.

## 1. Single Authoritative Interface (Web UI + Headless CLI Co-Evolution)

Web UI (`web/`) and Headless CLI (`crates/sc-cli`) are **two transports over one authoritative interface**, never two separate feature implementations.

- **One command contract**: Every player/agent gameplay action lives in `SeatCommand` (`crates/sc-core/src/v2/types.rs`). Both WebSocket UI (`ClientWsMsg::Cmd`) and headless HTTP CLI (`POST /api/room.cmd`, `sc-cli cmd`) deserialize into `SeatCommand` and execute through the single `RoomActor::execute_seat_command()` path (`crates/sc-server/src/room.rs`).
- **One state contract**: Every visible metric, cost, catalog, GDP, tax efficiency, tariff quote, and alert is projected by Rust `SeatView` (`crates/sc-core/src/v2/projection.rs`). Both the browser UI and `sc-cli state` consume that identical JSON projection.
- **One real-time sync bus**: Any action executed via `sc-cli` (command, `step`, `clock`, `ai`, `lua-reload`, `rollback`) runs inside the authoritative `RoomActor`, persists to SQLite, and immediately broadcasts live `Patch` / `ClockState` frames to all connected WebSocket browsers (`lord_subs` and `corp_subs`). Local agents attach to an already-open browser seat via `sc-cli room attach <room_id> --role <lord|corp>` (`copilot: true` on loopback only, never kicking the browser); live monitoring uses `sc-cli watch` (`observer: true`, never claiming the human seat or affecting `TimedLease` timers).

### Mandatory Co-Evolution Checklist for Every Feature or Change

When adding or modifying any gameplay command, rule, resource, or panel, complete every applicable item in the same change:

1. **Command & Schema**: Add/update the `SeatCommand` variant, its exhaustive arm in `SeatCommand::kind_name()`, its entry in `SeatCommand::schema_catalog()`, and the exhaustiveness test `seat_command_schema_catalog_is_exhaustive_and_roundtrips` in `crates/sc-core/src/v2/types.rs`. (`GET /api/v2/schema`, `sc-cli schema`, and `sc-cli cmd <type> k=v` update automatically from this single registry.)
2. **Authoritative Execution**: Implement state mutation in `crates/sc-core/src/v2/` and route through `RoomActor` (`crates/sc-server/src/room.rs`) so HTTP CLI and WebSocket UI share one execution, persistence, and broadcast path. Keep acting-seat `【CLI同步】` notices strictly scoped to the acting seat (zero cross-seat leakage).
3. **Projection & Headless Readability**: Expose new read fields in `SeatView` (`crates/sc-core/src/v2/projection.rs`) and surface actionable fields/IDs in `crates/sc-cli/src/render.rs` so an Agent playing purely via `sc-cli state` has full decision parity with a browser player.
4. **Web UI**: Render the feature in `web/js/` strictly from `SeatView` without duplicating server logic.

## 2. Core Simulation & Performance Invariants

- **Zero JS gameplay math**: Frontend JS (`web/js/`) is a pure view and input layer. Compute all physics, component & ship specs (`/api/v2/component.preview`, `/api/v2/blueprint.preview`, `/api/v2/ship_deck.preview`, `/api/v2/ship_refit.preview`), live JIT build quotes (`/api/v2/order.quote`, `sc-cli order-quote`), costs, recipes, GDP, tax efficiency, tariffs, Voronoi territory geometry, and tutorial completion in Rust.
- **Deterministic multi-core Rust & CPU saturation discipline (`.agents/rules/multicore-cpu-saturation.md`)**: Use pure-integer fixed-point `Milli(i64)` / `i128` / basis points (`bp`) and ordered `BTreeMap` / `BTreeSet` in `sc-core`. Parallelize independent workloads (polities, corporations, nobles/governors, planets, regional shipyards, fleets, ships, active battles/boardings, and monthly thread-local Lua evaluations) across performance cores via coarse-grained `rayon` read-gather + deterministic sorted-ID commit (`1T == 8T` bit-exact). Whenever a benchmark under-utilizes multi-core CPU (`user / real` low or workers idle in `ps -M`) or regresses in wall-clock speed, immediately profile with `SC_PROFILE_PHASES=1` and `sample <pid> 2` to find and fix the serial bottleneck or accidental deep clone before finishing. Keep `world.ledger.verify_invariants()` passing after every command and monthly tick.
- **Strict 3-Layer Formula & Logic Split (NO Hardcoded Gameplay Formulas in Rust — MANDATORY)**:
  - **Layer 1 (`data/v2/**/*.json`)**: ALL gameplay numeric parameters, tables, weights, curves, matrices, pricing coefficients, and thresholds MUST live in pure-integer JSON validated by `parse_strict_integer_json` (`sc-v2-data`). NEVER hardcode gameplay balance numbers inside Rust `.rs` files.
  - **Layer 2 (`scripts/v2/**/*.lua`)**: ALL tunable gameplay formulas, pricing rules, combat/intel/siege rules, maintenance rationing algorithms, shipbuilding revisions/refits, procedural future physics, crisis directors, and monthly AI strategies MUST live in pure-integer Lua 5.4.7 scripts (`sc-v2-lua`).
    - High-frequency daily formulas (`scripts/v2/formulas/daily_curves.lua`) MUST be authored in Lua `FormulaExprDag` and batch-baked into Rust L2 `BakedLutBank` once at startup / `lua-reload` (`DailyLuaCalls == 0`).
    - Monthly settlements, command handlers, quotes, and AI strategy rules MUST directly invoke the resident deterministic Lua 5.4.7 VM (`PolicyHost` / `policy_host::eval_world_lua_policy`) rather than duplicating parallel Rust formulas!
  - **Layer 3 (`crates/sc-core/src/v2/`)**: Rust is strictly limited to deterministic state containers, SFC ledger & `OriginCohort` conservation, Rayon multi-core scheduling, graph pathfinding / 3D grid geometry / Q30 fitting operators, LUT evaluation, and network/SQLite protocols.
  - **Mandatory Hot-Reload Override Proof**: Every newly added or migrated gameplay formula MUST include a unit test that mutates the JSON/Lua bundle and proves the runtime simulation output immediately changes without recompiling Rust.
- **Live persistence**: Persist live world state and `v2_cmd_log` continuously in SQLite (`crates/sc-storage`) so server restarts restore mid-month state cleanly.

## 3. UI & Copy Standards

- **Zero-flicker DOM updates**: Patch active V2 views through `morphHtml` (`web/js/dom_morph.js`) rather than replacing chamber containers with raw `innerHTML`, and use `decoding="sync"` on chamber artwork.
- **Visual-first presentation**: Keep primary screens centered on imagery, indicators, and player choices; fold secondary tables and rules into collapsible `<details class="v2-fold">`.
- **In-universe copy only**: Keep all player-facing UI text, tooltips, and tutorial copy strictly inside StarCompany's own setting; omit references to external game titles in user-visible strings.

## 4. Verification Gate (Run Before Finishing)

Every change is done only when all applicable checks pass:

```bash
rg -n "\b(HashMap|HashSet)\b" crates/sc-core/src/v2/ | rg -v "//"   # must return 0 matches (0 floats in sim logic; only galaxy_gen/territory_geom/log-format may use f64)
cargo test --release --workspace
cargo build --release -p sc-server -p sc-cli
node --check web/js/dom_morph.js web/js/lord_art.js web/js/lord_ui.js web/js/v2_client.js web/js/corp_v2_ui.js web/js/corp_art.js web/js/corp_v2_scene.js web/js/corp_tutorial.js web/js/galaxy_v2_map.js web/js/lord_tutorial.js web/js/market_prices_panel.js web/js/corp_lego_ui.js web/js/pitch_negotiation_ui.js web/js/space_city_ui.js web/js/patent_exchange_ui.js web/js/voyager_charter_ui.js web/js/ship_cutaway_tabs_ui.js web/js/blind_box_ui.js web/js/regional_shipyards_ui.js web/js/parliament_rebellion_ui.js web/js/void_swarm_ui.js web/js/ground_wild_ui.js web/js/ship_deck_svg.js web/js/ship_multideck_designer_ui.js
# For balance / AI / economy / combat / R&D / performance changes, run the multi-core 100-year 7-civ benchmark with timing (`sys / real < 0.20`):
cargo build --release -p sc-core --example two_century_7civ_swarm_bench && /usr/bin/time -p env SC_TRACE_DAILY_LUA=1 RAYON_NUM_THREADS=6 ./target/release/examples/two_century_7civ_swarm_bench 100 45
```

When modifying live gameplay commands, server sync, or V2 UI, additionally verify end-to-end against a running `sc-server` that:
- `sc-cli schema` and `sc-cli cmd` execute cleanly on the modified feature, and
- an open browser UI on the same room reflects `sc-cli` actions in real time without refreshing.

## 5. Explicit Reasoning Output

Always surface your reasoning in visible text responses (so CLI `stream-json` and remote logs capture the full thought process, not just final summaries):

- **Before acting**: State your diagnosis, chosen approach (including key trade-offs), and step-by-step plan.
- **During execution**: At each major step, note what you inspected or modified, what the output/test showed, and why you are moving to the next step.
- **At completion**: Summarize root causes, key decisions, modified files, verification output, and any remaining risks.
