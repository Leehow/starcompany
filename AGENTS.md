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

## 2. Core Simulation, 3-Layer Architecture & Performance Invariants

Detailed mandatory standards live in four always-on project rules (single source of truth):
- **Emergent Design & Anti-Hardcoding**: [`.agents/rules/emergent-design-no-hardcoding.md`](.agents/rules/emergent-design-no-hardcoding.md) — strictly forbid goal-seeking hardcoding, label/ID special-casing, conflated orthogonal axes, or artificial magic stabilizers; all social, economic, political, and military outcomes must emerge naturally from orthogonal modular architecture and genuine background/material differences.
- **Development & 3-Layer Split**: [`.agents/rules/three-layer-dev-standards.md`](.agents/rules/three-layer-dev-standards.md) — pure-integer JSON (`data/v2/`) + Lua 5.4.7 (`scripts/v2/`, auto-baked daily LUTs/rules + live monthly/command/AI VM) + Rust operator kernel (`crates/sc-core/src/v2/`), zero silent `official_base` fallbacks, zero dead/duplicate Lua scripts, and mandatory hot-reload override tests.
- **Performance & Multi-Core Concurrency**: [`.agents/rules/multicore-cpu-saturation.md`](.agents/rules/multicore-cpu-saturation.md) — pure-integer `Milli(i64)` / `i128` / `bp` and `BTreeMap` / `BTreeSet`, unified zero-`swtch_pri` `crate::v2::daily_pool` (never `rayon::par_iter()` in simulation ticks), `DailyLuaCalls == 0`, zero hot `Value::pointer` / deep clones, and immediate profiling on `sys / real >= 0.20` or `> 10%` regression.
- **Acceptance Standards & Gates**: [`.agents/rules/acceptance-gates.md`](.agents/rules/acceptance-gates.md) — exact pass/fail thresholds for static checks, workspace tests, uncontended `p0_gate`, 100-year (`<= 95s`, `P95 <= 2.20ms`, `1T == 5T`) and 400-year (`<= 390s`, `P95 <= 2.50ms`, multi-cycle Swarm closure) benchmarks, and live E2E sync.
- **Zero JS gameplay math**: Frontend JS (`web/js/`) is a pure view and input layer; compute all specs, previews (`/api/v2/component.preview`, `/api/v2/blueprint.preview`, `/api/v2/ship_deck.preview`, `/api/v2/ship_refit.preview`), JIT quotes (`/api/v2/order.quote`, `sc-cli order-quote`), economy, geometry, and tutorials on the Rust/Lua backend using the active room bundle.
- **Live persistence**: Persist live world state and `v2_cmd_log` continuously in SQLite (`crates/sc-storage`) with `world.ledger.verify_invariants()` passing after every command and monthly tick.

## 3. UI & Copy Standards

- **Zero-flicker DOM updates**: Patch active V2 views through `morphHtml` (`web/js/dom_morph.js`) rather than replacing chamber containers with raw `innerHTML`, and use `decoding="sync"` on chamber artwork.
- **Visual-first presentation**: Keep primary screens centered on imagery, indicators, and player choices; fold secondary tables and rules into collapsible `<details class="v2-fold">`.
- **In-universe copy only**: Keep all player-facing UI text, tooltips, and tutorial copy strictly inside StarCompany's own setting; omit references to external game titles in user-visible strings.

## 4. Verification Gate (Run Before Finishing)

Every change must pass all applicable checks and quantitative thresholds defined in [`.agents/rules/acceptance-gates.md`](.agents/rules/acceptance-gates.md):

```bash
rg -n "\b(HashMap|HashSet)\b" crates/sc-core/src/v2/ | rg -v "//"   # 0 matches
CARGO_TARGET_DIR="$(pwd)/target" cargo test --release --workspace
RAYON_NUM_THREADS=5 CARGO_TARGET_DIR="$(pwd)/target" cargo test --release -p sc-core p0_gate_60_month_continuous_vs_30_month_reload_fresh_vm_is_bit_identical -- --nocapture
CARGO_TARGET_DIR="$(pwd)/target" cargo build --release -p sc-server -p sc-cli
./target/release/sc-cli mod-check
node --check web/js/*.js
# 100-year & 400-year benchmarks (required for sim/balance/AI/economy/combat/R&D/society/perf changes):
CARGO_TARGET_DIR="$(pwd)/target" cargo build --release -p sc-core --example two_century_7civ_swarm_bench
/usr/bin/time -p env SC_TRACE_DAILY_LUA=1 SC_PROFILE_PHASES=1 RAYON_NUM_THREADS=5 ./target/release/examples/two_century_7civ_swarm_bench 100 45
/usr/bin/time -p env SC_TRACE_DAILY_LUA=1 SC_PROFILE_PHASES=1 RAYON_NUM_THREADS=5 ./target/release/examples/two_century_7civ_swarm_bench 400 75
```

When modifying live gameplay commands, server sync, or V2 UI, additionally verify end-to-end against a running `sc-server` that:
- `sc-cli schema` and `sc-cli cmd` execute cleanly on the modified feature, and
- an open browser UI on the same room reflects `sc-cli` actions in real time without refreshing.

## 5. Explicit Reasoning Output

Always surface your reasoning in visible text responses (so CLI `stream-json` and remote logs capture the full thought process, not just final summaries):

- **Before acting**: State your diagnosis, chosen approach (including key trade-offs), and step-by-step plan.
- **During execution**: At each major step, note what you inspected or modified, what the output/test showed, and why you are moving to the next step.
- **At completion**: Summarize root causes, key decisions, modified files, verification output, and any remaining risks.
