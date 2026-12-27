# StarCompany V2 Modding Guide (3-Layer Pure-Integer Architecture)

StarCompany V2 separates **static numbers (Layer-1 JSON)**, **game rules, formulas & procedural future physics (Layer-2 Deterministic Lua 5.4.7)**, and **bottom-layer pure-integer math, fitting, LUT baking & simulation execution (Layer-3 Rust)**.

---

## 1. Directory Layout

```text
data/v2/                                 # Official base Layer-1 pure-integer JSON
  rules/core_rules.json                  # Economy, tax, domain cap, R&D & crisis toggles
  ai/weights.json                        # AI macro weights & cash floors
  units/ground_units.json                # Open catalog (up to 128 units via UnitBitSet)
  crises/{void_swarm,swarm_strains,wild_factions}.json
  physics/{domains,materials,components_gen0}.json
  governance/vassal_governor.json        # Feudal charter fees, governor retention & AI params
  economy/peacetime_and_pitch.json       # Peacetime dual-use ship modes & Admiralty pitch rules
  world/voyagers_blindbox_rebellion.json # Voyagers, BlindBox & Parliament/Rebellion params
  events/narrative_events.json           # Dual-perspective monthly narrative events
  formulas/luts.json                     # Daily-curve LUT domain/envelope contracts

scripts/v2/                              # Official base Layer-2 deterministic Lua 5.4.7
  types.lua                              # EmmyLua / LuaLS IDE autocomplete definitions
  formulas/daily_curves.lua              # Builds FormulaExprDag baked ONCE into Rust LUTs
  cosmos/{generate,eval}.lua             # Per-match hidden future physics (transient TruthHost)
  ai/{corp_science_ai,sovereign_and_corp_ai}.lua
  directors/{swarm_director,wild_director}.lua
  governance/vassal_governor.lua
  economy/peacetime_policy.lua
  world/{parliament_rebellion,blind_box_and_voyagers}.lua
  narrative/events.lua

schemas/v2/*.schema.json                 # JSON Schema 2020-12 definitions
mods/                                    # User & example Mods
  example_fast_crises/                   # Tuning patch Mod
  example_custom_physics_and_unit/       # Content (22nd unit) + Physics patch + Lua override Mod
```

---

## 2. Hard Invariants (Checked Fail-Closed by `sc-cli mod-check`)

1. **Pure-Integer JSON Gate**:
   - **Zero floating-point numbers** (`1.5`, `1e3`) anywhere in JSON. Use fixed-point basis points (`10000 = 100% = 1.00x`) or `Milli` (`1000 = 1.0 Cr`).
   - **Zero duplicate keys** in any JSON object.
   - **`null` is forbidden as delete** in `patches/`; use explicit `"remove": ["path/to/key"]`.
2. **Deterministic Lua 5.4.7 Bytecode Gate**:
   - **Zero floats**: decimal literals, `/` float division, and `^` float exponentiation are rejected at bytecode verification. Use integer floor division `//` and `CTX.mul_bp`, `CTX.mul_div_round`, `CTX.isqrt`, `CTX.pow_bp`, `CTX.sigmoid_alg_bp`, `CTX.lorentzian_2d_bp`.
   - **Zero non-deterministic iteration**: `pairs` and `next` are stripped; use `ipairs` or Rust-sorted `spairs(tbl)`.
   - **Zero mutable upvalues (`OP_SETUPVAL`)**: all script modules must be pure & stateless.
   - **Zero daily hot-path Lua calls**: high-frequency combat/market curves belong in `formulas/daily_curves.lua` (baked into native Rust LUTs in `< 3 ms`).
3. **Zero-Leakage Procedural Physics**:
   - `cosmos/generate.lua` and `cosmos/eval.lua` execute ONLY inside an isolated transient `TruthHost` VM dropped immediately after sampling.
   - `x1_bp <= 6000` must remain strictly invariant to high-energy hidden parameters (`0-bit` low-energy side-channel isolation).

---

## 3. Creating a Mod

Every Mod lives in its own folder with a `manifest.json`:

```json
{
  "id": "my_custom_mod",
  "name": "My Custom Mod",
  "version": "1.0.0",
  "load_order": 200,
  "dependencies": ["base"],
  "overrides": ["physics/domains"]
}
```

- **`definitions/`**: Insert-only new entries (e.g., `definitions/units/ground_units.json` adding a 22nd..128th ground/boarding unit with full `theater_adaptability_bp` and `counter_rules`). Conflicts with existing keys fail closed unless declared in `overrides`.
- **`patches/`**: Targeted edits using `{"target": "/path", "set": {...}, "replace": {...}, "remove": [...]}`.
- **`scripts/`**: Drops in or overrides any Lua module relative to `scripts/v2/` (e.g., `scripts/economy/peacetime_policy.lua`).

### Validating Your Mod Before Playing

```bash
sc-cli mod-check
sc-cli mod-check --mod mods/example_fast_crises
sc-cli mod-check --mod mods/example_custom_physics_and_unit
```

`sc-cli mod-check` runs the strict JSON integer gate, mod merge conflict checker, Lua 5.4 bytecode verifier, transient `TruthHost` LUT baker (`< 3 ms` target), and 0-Tick smoke tests across every Lua script.

---

## 4. Live Hot-Reload vs New-Room Rules

- **Safe Live Hot-Reload (`sc-cli data-reload` / UI reload)**:
  - Tuning existing JSON numbers, patching Lua formulas (`daily_curves.lua`, `peacetime_policy.lua`, `swarm_director.lua`, etc.), or updating `cosmos/eval.lua` (bumps `law_epoch` without altering immutable `cosmos_genesis_id` or already-built ships!).
  - Every failed hot-reload (float JSON, bad Lua opcode, gas overflow) fails closed and keeps the live room VM 100% untouched.
- **Requires a Fresh Room**:
  - Adding, removing, or reordering catalog IDs (`dense_id_tables`, such as adding a 22nd ground unit in `definitions/units/ground_units.json`) is strictly rejected during mid-match hot-reload so dense bitset indices never shift mid-save.
