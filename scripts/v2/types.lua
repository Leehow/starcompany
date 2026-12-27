---@meta
--- StarCompany V2 Deterministic Lua 5.4.7 Sandbox Type Declarations (`scripts/v2/types.lua`)
--- Hard Rules enforced by Rust bytecode gate (`verify_lua54_bytecode`):
---   - ZERO floats (no decimal literals, no `/` float division, no `^` float power; use `//` and `CTX.*`).
---   - ZERO `pairs` / `next` / `os` / `io` / `debug` / `package`; use `ipairs` or `spairs(tbl)`.
---   - ZERO mutable upvalues (`OP_SETUPVAL` forbidden — keep scripts pure and stateless!).

---@class ScCtxMath
---@field clamp fun(x: integer, lo: integer, hi: integer): integer
---@field mul_bp fun(x: integer, bp: integer): integer
---@field mul_div_round fun(a: integer, b: integer, den: integer): integer
---@field isqrt fun(x: integer): integer
---@field icbrt fun(x: integer): integer
---@field pow_bp fun(base_bp: integer, exp_bp: integer): integer
---@field sigmoid_alg_bp fun(x: integer, center: integer, scale: integer): integer
---@field lorentzian_1d_bp fun(x: integer, center: integer, half_width: integer): integer
---@field lorentzian_2d_bp fun(x1: integer, c1: integer, w1: integer, x2: integer, c2: integer, w2: integer): integer
---@field sort_scored fun(items: { id: string, score: integer }[]): { id: string, score: integer }[]
---@field hash_range fun(seed: string, tag: string, index: integer, lo: integer, hi: integer): integer
CTX = {}

---@class ScExprBuilder
---@field input_x fun(self: ScExprBuilder): integer
---@field input_y fun(self: ScExprBuilder): integer
---@field const fun(self: ScExprBuilder, v: integer): integer
---@field add fun(self: ScExprBuilder, a: integer, b: integer): integer
---@field sub fun(self: ScExprBuilder, a: integer, b: integer): integer
---@field mul fun(self: ScExprBuilder, a: integer, b: integer): integer
---@field mul_bp fun(self: ScExprBuilder, a: integer, b: integer): integer
---@field div_round fun(self: ScExprBuilder, a: integer, b: integer): integer
---@field min fun(self: ScExprBuilder, a: integer, b: integer): integer
---@field max fun(self: ScExprBuilder, a: integer, b: integer): integer
---@field clamp fun(self: ScExprBuilder, x: integer, lo: integer, hi: integer): integer
---@field abs fun(self: ScExprBuilder, x: integer): integer
---@field select_lt fun(self: ScExprBuilder, lhs: integer, rhs: integer, then_v: integer, else_v: integer): integer
---@field select_le fun(self: ScExprBuilder, lhs: integer, rhs: integer, then_v: integer, else_v: integer): integer
---@field isqrt fun(self: ScExprBuilder, x: integer): integer
---@field icbrt fun(self: ScExprBuilder, x: integer): integer
---@field pow_bp fun(self: ScExprBuilder, base: integer, exp: integer): integer
---@field sigmoid_alg_bp fun(self: ScExprBuilder, x: integer, center: integer, scale: integer): integer
---@field lorentzian_1d_bp fun(self: ScExprBuilder, x: integer, center: integer, half_width: integer): integer
---@field lorentzian_2d_bp fun(self: ScExprBuilder, x1: integer, c1: integer, w1: integer, x2: integer, c2: integer, w2: integer): integer
---@field finish fun(self: ScExprBuilder): table[]

---@class ScExprFactory
---@field new fun(): ScExprBuilder
EXPR = {}

--- Deterministic Rust-sorted key iterator (replaces non-deterministic Lua `pairs`).
---@generic K, V
---@param tbl table<K, V>
---@return fun(): K?, V?
function spairs(tbl) end

--- Read-only deeply frozen compiled Layer-1 JSON root (`data/v2/` merged with active Mods).
---@class ScFrozenData
---@field rules { core_rules: table<string, any> }
---@field ai { weights: table<string, integer> }
---@field events { narrative_events: table<string, table> }
---@field formulas { luts_1d: table<string, table> }
---@field units { ground_units: table<string, table> }
---@field crises { void_swarm: table, swarm_strains: table<string, table>, wild_factions: table }
---@field physics { domains: table, materials: table, components_gen0: table }
---@field governance { vassal_governor: table<string, integer> }
---@field economy { peacetime_and_pitch: { pitch: table<string, integer>, peacetime_modes: table<string, table> } }
---@field world { voyagers_blindbox_rebellion: { voyagers: table, blind_box: table, rebellion_parliament: table } }
DATA = {}
