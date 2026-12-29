//! Hardened deterministic Lua 5.4.7 sandbox (`06_final_design.md §3.2`).
//!
//! Enforces:
//! - Real `mlua 0.10.5` `lua.set_memory_limit(32 MiB)`.
//! - Per-hook independent instruction gas (`250_000` VM instructions, reset on every hook call).
//! - Bytecode gate (`verify_lua54_bytecode`) rejecting floats, `/`, `^`, and `OP_SETUPVAL`.
//! - Stripped unsafe/nondeterministic stdlibs (`os`, `io`, `debug`, `package`, `pairs`, `next`, etc.).
//! - Cleared string arithmetic metamethods (`"1.5" + 1` throws error).
//! - Whitelisted integer-only `math`, strict integer `tonumber`, float-free `string.format`, pointer-free `tostring`.
//! - Rust-sorted `spairs`, `CTX` `i128` pure-integer math, `EXPR` `FormulaExprDag` builder, native frozen `DATA`.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use mlua::{
    Error as MluaError, Function, HookTriggers, Lua, LuaOptions, LuaSerdeExt, MetaMethod, StdLib,
    Table, Value, VmState,
};
use serde_json::Value as JsonValue;

use sc_v2_data::hash::Sha256;
use sc_v2_data::ops::math;

use crate::bytecode_gate::verify_lua54_bytecode;
use crate::LuaHostError;

pub const DEFAULT_VM_MEMORY_LIMIT_BYTES: usize = 32 * 1024 * 1024;
pub const DEFAULT_HOOK_GAS_INSTRUCTIONS: u64 = 250_000;
const GAS_HOOK_STRIDE: u32 = 5_000;

/// Reusable per-hook gas budget controller installed on a sandboxed `mlua::Lua` VM.
#[derive(Clone)]
pub struct GasController {
    remaining: Arc<AtomicU64>,
}

impl GasController {
    pub fn new(initial: u64) -> Self {
        Self {
            remaining: Arc::new(AtomicU64::new(initial)),
        }
    }

    pub fn reset(&self, budget: u64) {
        self.remaining.store(budget, Ordering::Relaxed);
    }

    pub fn consume(&self, cost: u64) -> Result<(), MluaError> {
        let prev = self.remaining.fetch_sub(cost.min(u64::MAX / 2), Ordering::Relaxed);
        if prev <= cost {
            self.remaining.store(0, Ordering::Relaxed);
            return Err(MluaError::RuntimeError(
                "LUA_GAS_EXHAUSTED: script exceeded per-hook deterministic gas budget".to_string(),
            ));
        }
        Ok(())
    }
}

/// Pure-Lua `EXPR` builder helper installed by host BEFORE user scripts load (so it builds
/// plain integer tables deserializing directly into `sc_v2_data::ops::lut::FormulaExprDag`).
const EXPR_BUILDER_LUA: &str = r#"
local _setmetatable = setmetatable
local EXPR = {}
local BuilderMT = {}
BuilderMT.__index = BuilderMT

local function push_node(self, node)
  local n = #self._nodes
  self._nodes[n + 1] = node
  return n
end

function BuilderMT:input_x() return push_node(self, { op = "input_x" }) end
function BuilderMT:input_y() return push_node(self, { op = "input_y" }) end
function BuilderMT:const(v) return push_node(self, { op = "const", value = v }) end
function BuilderMT:add(a, b) return push_node(self, { op = "add", a = a, b = b }) end
function BuilderMT:sub(a, b) return push_node(self, { op = "sub", a = a, b = b }) end
function BuilderMT:mul(a, b) return push_node(self, { op = "mul", a = a, b = b }) end
function BuilderMT:mul_bp(a, b) return push_node(self, { op = "mul_bp", a = a, b = b }) end
function BuilderMT:div_round(a, b) return push_node(self, { op = "div_round", a = a, b = b }) end
function BuilderMT:min(a, b) return push_node(self, { op = "min", a = a, b = b }) end
function BuilderMT:max(a, b) return push_node(self, { op = "max", a = a, b = b }) end
function BuilderMT:clamp(x, lo, hi) return push_node(self, { op = "clamp", x = x, lo = lo, hi = hi }) end
function BuilderMT:abs(x) return push_node(self, { op = "abs", x = x }) end
function BuilderMT:select_lt(lhs, rhs, t, e) return push_node(self, { op = "select_lt", lhs = lhs, rhs = rhs, then_v = t, else_v = e }) end
function BuilderMT:select_le(lhs, rhs, t, e) return push_node(self, { op = "select_le", lhs = lhs, rhs = rhs, then_v = t, else_v = e }) end
function BuilderMT:isqrt(x) return push_node(self, { op = "isqrt", x = x }) end
function BuilderMT:icbrt(x) return push_node(self, { op = "icbrt", x = x }) end
function BuilderMT:pow_bp(base, exp) return push_node(self, { op = "pow_bp", base = base, exp = exp }) end
function BuilderMT:sigmoid_alg_bp(x, center, scale) return push_node(self, { op = "sigmoid_alg_bp", x = x, center = center, scale = scale }) end
function BuilderMT:lorentzian_1d_bp(x, center, half_width) return push_node(self, { op = "lorentzian_1d_bp", x = x, center = center, half_width = half_width }) end
function BuilderMT:lorentzian_2d_bp(x1, c1, w1, x2, c2, w2) return push_node(self, { op = "lorentzian_2d_bp", x1 = x1, c1 = c1, w1 = w1, x2 = x2, c2 = c2, w2 = w2 }) end
function BuilderMT:finish() return self._nodes end

function EXPR.new()
  return _setmetatable({ _nodes = {} }, BuilderMT)
end

return EXPR
"#;

/// Create a fully hardened deterministic V2 Lua 5.4.7 VM with frozen `DATA`, `CTX`, `EXPR`, `spairs`,
/// `32 MiB` memory limit, and per-hook Gas hook.
pub fn create_hardened_v2_lua(
    data_root: &JsonValue,
    memory_limit_bytes: usize,
) -> Result<(Lua, GasController), LuaHostError> {
    let libs = StdLib::TABLE | StdLib::STRING | StdLib::MATH | StdLib::UTF8;
    let lua = Lua::new_with(libs, LuaOptions::default())
        .map_err(|e| LuaHostError::Lua(format!("create Lua VM failed: {e}")))?;

    // 1. Install `EXPR` builder BEFORE stripping `setmetatable`.
    let expr_tbl: Table = lua
        .load(EXPR_BUILDER_LUA)
        .set_name("@host_expr_builder.lua")
        .eval()
        .map_err(|e| LuaHostError::Lua(format!("install EXPR builder failed: {e}")))?;

    // 2. Clear string arithmetic metamethods (`"1.5" + 1` -> runtime error, NEVER float coercion!).
    let clear_str_mt_lua = r#"
      local mt = getmetatable("")
      if mt then
        for _, mm in ipairs({"__add","__sub","__mul","__div","__idiv","__mod","__pow","__unm"}) do
          mt[mm] = nil
        end
      end
    "#;
    lua.load(clear_str_mt_lua)
        .set_name("@host_clear_str_mt.lua")
        .exec()
        .map_err(|e| LuaHostError::Lua(format!("clear string arithmetic metamethods failed: {e}")))?;

    let globals = lua.globals();

    // 3. Build native frozen `DATA` table (read-only proxy rejecting any `__newindex` mutation!).
    let raw_data = json_to_pure_int_lua(&lua, data_root)?;
    let frozen_data = freeze_lua_value(&lua, raw_data)?;
    globals
        .set("DATA", frozen_data)
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;

    // 4. Install deterministic `CTX` pure-integer i128 operators.
    let ctx_tbl = build_ctx_table(&lua)?;
    let frozen_ctx = freeze_lua_table(&lua, ctx_tbl)?;
    globals
        .set("CTX", frozen_ctx)
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;

    let frozen_expr = freeze_lua_table(&lua, expr_tbl)?;
    globals
        .set("EXPR", frozen_expr)
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;

    // 5. Install Rust-sorted deterministic `spairs` (handles both normal and frozen proxy tables!).
    let spairs_fn = lua
        .create_function(|lua_ctx, tbl: Table| {
            let backing = unwrap_readonly_table(&tbl);
            let mut entries: Vec<(SortKey, Value, Value)> = Vec::new();
            for pair in backing.pairs::<Value, Value>() {
                let (k, v) = pair?;
                let sk = SortKey::from_lua(&k)?;
                entries.push((sk, k, v));
            }
            entries.sort_by(|a, b| a.0.cmp(&b.0));

            let keys_tbl = lua_ctx.create_table_with_capacity(entries.len(), 0)?;
            let vals_tbl = lua_ctx.create_table_with_capacity(entries.len(), 0)?;
            for (idx, (_, k, v)) in entries.into_iter().enumerate() {
                let i = (idx + 1) as i64;
                keys_tbl.set(i, k)?;
                vals_tbl.set(i, v)?;
            }
            let iter = lua_ctx.create_function(move |_, (state, idx): (Table, i64)| {
                let next_idx = idx + 1;
                let ks: Table = state.get(1)?;
                let vs: Table = state.get(2)?;
                let k: Value = ks.get(next_idx)?;
                if matches!(k, Value::Nil) {
                    Ok((Value::Nil, Value::Nil))
                } else {
                    let v: Value = vs.get(next_idx)?;
                    Ok((k, v))
                }
            })?;
            // Wait: Lua `for k, v in spairs(t)` calls `iter(state, prev_k)` where prev_k is the KEY,
            // so track index via a small stateless closure wrapper OR numeric stateful Rust closure!
            // Using a pure Rust stateful closure iterator is 100% deterministic (zero Lua upvalues!).
            let _ = iter;
            let cursor = std::sync::atomic::AtomicUsize::new(0);
            let len = keys_tbl.raw_len();
            let next_fn = lua_ctx.create_function(move |_, ()| {
                let i = cursor.fetch_add(1, Ordering::Relaxed) + 1;
                if i > len {
                    Ok((Value::Nil, Value::Nil))
                } else {
                    let k: Value = keys_tbl.raw_get(i as i64)?;
                    let v: Value = vals_tbl.raw_get(i as i64)?;
                    Ok((k, v))
                }
            })?;
            Ok(next_fn)
        })
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    globals
        .set("spairs", spairs_fn)
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;

    // 6. Strict integer-only `tonumber` (rejects `"1.5"`, `"1e3"`, hex floats!).
    let strict_tonumber = lua
        .create_function(|_, (val, base): (Value, Option<u32>)| -> mlua::Result<Value> {
            match val {
                Value::Integer(i) => Ok(Value::Integer(i)),
                Value::String(s) => {
                    let txt = s.to_str()?;
                    let trimmed = txt.trim();
                    let radix = base.unwrap_or(10);
                    if !(2..=36).contains(&radix) {
                        return Ok(Value::Nil);
                    }
                    match i64::from_str_radix(trimmed, radix) {
                        Ok(i) => Ok(Value::Integer(i)),
                        Err(_) => Ok(Value::Nil),
                    }
                }
                _ => Ok(Value::Nil),
            }
        })
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    globals
        .set("tonumber", strict_tonumber)
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;

    // 7. Pointer-free deterministic `tostring`.
    let safe_tostring = lua
        .create_function(|_, val: Value| -> mlua::Result<String> {
            Ok(match val {
                Value::Nil => "nil".to_string(),
                Value::Boolean(b) => b.to_string(),
                Value::Integer(i) => i.to_string(),
                Value::String(s) => s.to_str()?.to_string(),
                Value::Table(_) => "<table>".to_string(),
                Value::Function(_) => "<function>".to_string(),
                Value::UserData(_) | Value::LightUserData(_) => "<userdata>".to_string(),
                Value::Thread(_) => "<thread>".to_string(),
                Value::Error(e) => format!("<error:{e}>"),
                Value::Number(_) => {
                    return Err(MluaError::RuntimeError(
                        "FLOATING_POINT_FORBIDDEN: tostring received float".to_string(),
                    ));
                }
                Value::Other(_) => "<other>".to_string(),
            })
        })
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    globals
        .set("tostring", safe_tostring)
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;

    // 8. Whitelist integer-only `math` table.
    let old_math: Table = globals
        .get("math")
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    let safe_math = lua
        .create_table()
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    for key in [
        "abs",
        "min",
        "max",
        "floor",
        "ceil",
        "tointeger",
        "ult",
        "maxinteger",
        "mininteger",
    ] {
        let v: Value = old_math
            .get(key)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        safe_math
            .set(key, v)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    }
    globals
        .set("math", freeze_lua_table(&lua, safe_math)?)
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;

    // 9. Harden `string`: wrap `string.format` to reject `%e/%E/%f/%F/%g/%G/%a/%A`, ban `pack/unpack/packsize/dump`.
    let str_tbl: Table = globals
        .get("string")
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    let raw_format: Function = str_tbl
        .get("format")
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    let safe_format = lua
        .create_function(move |_, args: mlua::MultiValue| -> mlua::Result<Value> {
            if let Some(Value::String(fmt)) = args.front() {
                let s = fmt.to_str()?;
                let bytes = s.as_bytes();
                let mut i = 0;
                while i < bytes.len() {
                    if bytes[i] == b'%' {
                        i += 1;
                        if i < bytes.len() && bytes[i] == b'%' {
                            i += 1;
                            continue;
                        }
                        while i < bytes.len()
                            && matches!(bytes[i], b'-' | b'+' | b' ' | b'#' | b'0'..=b'9' | b'.')
                        {
                            i += 1;
                        }
                        if i < bytes.len()
                            && matches!(bytes[i], b'e' | b'E' | b'f' | b'F' | b'g' | b'G' | b'a' | b'A')
                        {
                            return Err(MluaError::RuntimeError(format!(
                                "FLOATING_POINT_FORBIDDEN: string.format specifier '%{}' is banned",
                                bytes[i] as char
                            )));
                        }
                    }
                    i += 1;
                }
            }
            raw_format.call::<Value>(args)
        })
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    str_tbl
        .set("format", safe_format)
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    for banned_str in ["pack", "unpack", "packsize", "dump"] {
        str_tbl
            .set(banned_str, Value::Nil)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    }

    // 10. Strip unsafe / nondeterministic globals (`pairs`, `next`, `raw*`, `get/setmetatable`, `load*`, `os`, `io`, `debug`, `package`, `collectgarbage`).
    for banned in [
        "os",
        "io",
        "debug",
        "dofile",
        "loadfile",
        "package",
        "collectgarbage",
        "pairs",
        "next",
        "rawequal",
        "rawget",
        "rawset",
        "rawlen",
        "getmetatable",
        "setmetatable",
        "load",
        "loadstring",
    ] {
        globals
            .set(banned, Value::Nil)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    }

    // 11. Freeze `_G` globals against script mutation (`__newindex` error).
    let g_mt = lua
        .create_table()
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    g_mt.set(
        MetaMethod::NewIndex.name(),
        lua.create_function(|_, (_t, k, _v): (Value, Value, Value)| -> mlua::Result<()> {
            Err(MluaError::RuntimeError(format!(
                "SANDBOX_READONLY_GLOBAL: mutating global `{k:?}` is forbidden"
            )))
        })
        .map_err(|e| LuaHostError::Lua(e.to_string()))?,
    )
    .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    globals.set_metatable(Some(g_mt));

    // 12. Apply real `mlua 0.10.5` `set_memory_limit` (32 MiB) AFTER sandbox setup.
    lua.set_memory_limit(memory_limit_bytes)
        .map_err(|e| LuaHostError::Lua(format!("set_memory_limit failed: {e}")))?;

    // 13. Install per-hook independent Gas instruction limit hook.
    let gas = GasController::new(DEFAULT_HOOK_GAS_INSTRUCTIONS);
    let gas_hook = gas.clone();
    lua.set_hook(
        HookTriggers::new().every_nth_instruction(GAS_HOOK_STRIDE),
        move |_lua, _dbg| {
            gas_hook.consume(u64::from(GAS_HOOK_STRIDE))?;
            Ok(VmState::Continue)
        },
    );

    Ok((lua, gas))
}

/// Compile a Lua source chunk, dump its Lua 5.4.7 bytecode, and pass it through the strict
/// integer/stateless `bytecode_gate` BEFORE allowing execution!
pub fn compile_and_verify_chunk(
    lua: &Lua,
    script_name: &str,
    source: &str,
) -> Result<Vec<u8>, LuaHostError> {
    let func: Function = lua
        .load(source)
        .set_name(format!("@{script_name}"))
        .into_function()
        .map_err(|e| LuaHostError::Lua(format!("compile `{script_name}` failed: {e}")))?;
    let dumped = func.dump(false);
    verify_lua54_bytecode(script_name, &dumped)?;
    Ok(dumped)
}

/// Load a pre-verified bytecode chunk and evaluate it into a Lua Value under a fresh Gas budget.
pub fn eval_verified_chunk<R: mlua::FromLua>(
    lua: &Lua,
    gas: &GasController,
    script_name: &str,
    bytecode: &[u8],
    gas_budget: u64,
) -> Result<R, LuaHostError> {
    gas.reset(gas_budget);
    lua.load(bytecode)
        .set_name(format!("@{script_name}"))
        .set_mode(mlua::ChunkMode::Binary)
        .eval::<R>()
        .map_err(|e| LuaHostError::Lua(format!("execute `{script_name}` failed: {e}")))
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum SortKey {
    Int(i64),
    Str(String),
    Bool(bool),
}

impl SortKey {
    fn from_lua(v: &Value) -> mlua::Result<Self> {
        match v {
            Value::Integer(i) => Ok(Self::Int(*i)),
            Value::String(s) => Ok(Self::Str(s.to_str()?.to_string())),
            Value::Boolean(b) => Ok(Self::Bool(*b)),
            other => Err(MluaError::RuntimeError(format!(
                "spairs forbids non-deterministic key type `{}`",
                other.type_name()
            ))),
        }
    }
}

fn unwrap_readonly_table(tbl: &Table) -> Table {
    if let Some(mt) = tbl.metatable() {
        if let Ok(Some(target)) = mt.get::<Option<Table>>("__sc_ro_target") {
            return target;
        }
    }
    tbl.clone()
}

/// Serde iterates raw Lua keys. A frozen DATA table has no raw keys: copy its
/// backing entries (including nested proxies) into private result tables, never
/// exposing the mutable backing tables to Lua. Bound expansion of cyclic results.
pub(crate) fn materialize_baked_rules(lua: &Lua, value: Value) -> Result<Value, LuaHostError> {
    fn copy(lua: &Lua, value: Value, depth: usize, remaining: &mut usize) -> mlua::Result<Value> {
        let Value::Table(table) = value else { return Ok(value) };
        if depth == 0 {
            return Err(MluaError::RuntimeError("cyclic or deeply nested baked rule".into()));
        }
        let result = lua.create_table()?;
        for pair in unwrap_readonly_table(&table).pairs::<Value, Value>() {
            let (key, child) = pair?;
            *remaining = remaining.checked_sub(1).ok_or_else(||
                MluaError::RuntimeError("baked rule output too large".into()))?;
            result.raw_set(key, copy(lua, child, depth - 1, remaining)?)?;
        }
        Ok(Value::Table(result))
    }
    let mut remaining = DEFAULT_HOOK_GAS_INSTRUCTIONS as usize;
    copy(lua, value, 64, &mut remaining).map_err(|err| LuaHostError::Lua(err.to_string()))
}

fn freeze_lua_value(lua: &Lua, val: Value) -> Result<Value, LuaHostError> {
    match val {
        Value::Table(tbl) => Ok(Value::Table(freeze_lua_table(lua, tbl)?)),
        other => Ok(other),
    }
}

fn freeze_lua_table(lua: &Lua, raw: Table) -> Result<Table, LuaHostError> {
    // Recursively freeze child tables inside `raw` first.
    let frozen_children = lua
        .create_table()
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    for pair in raw.pairs::<Value, Value>() {
        let (k, v) = pair.map_err(|e| LuaHostError::Lua(e.to_string()))?;
        let fv = freeze_lua_value(lua, v)?;
        frozen_children
            .raw_set(k, fv)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    }

    let proxy = lua
        .create_table()
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    let mt = lua
        .create_table()
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    let backing_for_len = frozen_children.clone();
    mt.set("__sc_ro_target", frozen_children.clone())
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    mt.set(MetaMethod::Index.name(), frozen_children)
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    mt.set(
        MetaMethod::Len.name(),
        lua.create_function(move |_, _: Value| Ok(backing_for_len.raw_len()))
            .map_err(|e| LuaHostError::Lua(e.to_string()))?,
    )
    .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    mt.set(
        MetaMethod::NewIndex.name(),
        lua.create_function(|_, (_t, k, _v): (Value, Value, Value)| -> mlua::Result<()> {
            Err(MluaError::RuntimeError(format!(
                "SANDBOX_READONLY_DATA: attempted to mutate frozen key `{k:?}`"
            )))
        })
        .map_err(|e| LuaHostError::Lua(e.to_string()))?,
    )
    .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    proxy.set_metatable(Some(mt));
    Ok(proxy)
}

fn json_to_pure_int_lua(lua: &Lua, val: &JsonValue) -> Result<Value, LuaHostError> {
    match val {
        JsonValue::Null => Ok(Value::Nil),
        JsonValue::Bool(b) => Ok(Value::Boolean(*b)),
        JsonValue::Number(n) => {
            let i = n.as_i64().ok_or_else(|| {
                LuaHostError::Lua(format!("non-integer JSON number `{n}` rejected in DATA"))
            })?;
            Ok(Value::Integer(i))
        }
        JsonValue::String(s) => Ok(Value::String(
            lua.create_string(s)
                .map_err(|e| LuaHostError::Lua(e.to_string()))?,
        )),
        JsonValue::Array(arr) => {
            let tbl = lua
                .create_table_with_capacity(arr.len(), 0)
                .map_err(|e| LuaHostError::Lua(e.to_string()))?;
            for (idx, item) in arr.iter().enumerate() {
                tbl.raw_set((idx + 1) as i64, json_to_pure_int_lua(lua, item)?)
                    .map_err(|e| LuaHostError::Lua(e.to_string()))?;
            }
            Ok(Value::Table(tbl))
        }
        JsonValue::Object(map) => {
            let tbl = lua
                .create_table_with_capacity(0, map.len())
                .map_err(|e| LuaHostError::Lua(e.to_string()))?;
            for (k, v) in map {
                tbl.raw_set(k.as_str(), json_to_pure_int_lua(lua, v)?)
                    .map_err(|e| LuaHostError::Lua(e.to_string()))?;
            }
            Ok(Value::Table(tbl))
        }
    }
}

fn build_ctx_table(lua: &Lua) -> Result<Table, LuaHostError> {
    let ctx = lua
        .create_table()
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;

    ctx.set(
        "mul_bp",
        lua.create_function(|_, (a, b): (i64, i64)| Ok(math::mul_bp(a, b)))
            .map_err(|e| LuaHostError::Lua(e.to_string()))?,
    )
    .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    ctx.set(
        "mul_div_round",
        lua.create_function(|_, (a, b, d): (i64, i64, i64)| Ok(math::mul_div_round(a, b, d)))
            .map_err(|e| LuaHostError::Lua(e.to_string()))?,
    )
    .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    ctx.set(
        "clamp",
        lua.create_function(|_, (x, lo, hi): (i64, i64, i64)| Ok(math::clamp_i64(x, lo, hi)))
            .map_err(|e| LuaHostError::Lua(e.to_string()))?,
    )
    .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    ctx.set(
        "isqrt",
        lua.create_function(|_, x: i64| Ok(math::isqrt_i64(x)))
            .map_err(|e| LuaHostError::Lua(e.to_string()))?,
    )
    .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    ctx.set(
        "icbrt",
        lua.create_function(|_, x: i64| Ok(math::icbrt_i64(x)))
            .map_err(|e| LuaHostError::Lua(e.to_string()))?,
    )
    .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    ctx.set(
        "pow_bp",
        lua.create_function(|_, (base, exp): (i64, i64)| Ok(math::pow_bp(base, exp)))
            .map_err(|e| LuaHostError::Lua(e.to_string()))?,
    )
    .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    ctx.set(
        "sigmoid_alg_bp",
        lua.create_function(|_, (x, c, s): (i64, i64, i64)| Ok(math::sigmoid_alg_bp(x, c, s)))
            .map_err(|e| LuaHostError::Lua(e.to_string()))?,
    )
    .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    ctx.set(
        "lorentzian_1d_bp",
        lua.create_function(|_, (x, c, w): (i64, i64, i64)| Ok(math::lorentzian_1d_bp(x, c, w)))
            .map_err(|e| LuaHostError::Lua(e.to_string()))?,
    )
    .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    ctx.set(
        "lorentzian_2d_bp",
        lua.create_function(|_, (x1, c1, w1, x2, c2, w2): (i64, i64, i64, i64, i64, i64)| {
            Ok(math::lorentzian_2d_bp(x1, c1, w1, x2, c2, w2))
        })
        .map_err(|e| LuaHostError::Lua(e.to_string()))?,
    )
    .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    // Deterministic score-descending tie-broken sorter: `CTX.sort_scored({{id="a", score=10}, ...})`
    ctx.set(
        "sort_scored",
        lua.create_function(|lua_ctx, items: Table| {
            let mut rows: Vec<(i64, String, Table)> = Vec::new();
            for pair in items.sequence_values::<Table>() {
                let row = pair?;
                let score: i64 = row.get("score")?;
                let id: String = row.get("id")?;
                rows.push((score, id, row));
            }
            rows.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
            let out = lua_ctx.create_table_with_capacity(rows.len(), 0)?;
            for (i, (_, _, row)) in rows.into_iter().enumerate() {
                out.raw_set((i + 1) as i64, row)?;
            }
            Ok(out)
        })
        .map_err(|e| LuaHostError::Lua(e.to_string()))?,
    )
    .map_err(|e| LuaHostError::Lua(e.to_string()))?;

    // Pure-integer deterministic SHA-256 range sampler:
    // `CTX.hash_range(seed_str, tag, index, lo, hi) -> i64 in [lo, hi]`
    ctx.set(
        "hash_range",
        lua.create_function(|_, (seed_str, tag, index, lo, hi): (String, String, i64, i64, i64)| {
            Ok(deterministic_hash_range(&seed_str, &tag, index, lo, hi))
        })
        .map_err(|e| LuaHostError::Lua(e.to_string()))?,
    )
    .map_err(|e| LuaHostError::Lua(e.to_string()))?;

    Ok(ctx)
}

/// Pure-integer deterministic SHA-256 range draw in inclusive `[lo, hi]`.
/// Domain-separated by length-prefixed `seed_str`, `tag`, and `index` (ZERO floats, ZERO platform drift).
pub fn deterministic_hash_range(seed_str: &str, tag: &str, index: i64, lo: i64, hi: i64) -> i64 {
    let (min_v, max_v) = if lo <= hi { (lo, hi) } else { (hi, lo) };
    if min_v == max_v {
        return min_v;
    }
    let mut hasher = Sha256::new();
    hasher.update(b"sc_v2_hash_range_v1:");
    hasher.update(&(seed_str.len() as u64).to_le_bytes());
    hasher.update(seed_str.as_bytes());
    hasher.update(b"\0");
    hasher.update(&(tag.len() as u64).to_le_bytes());
    hasher.update(tag.as_bytes());
    hasher.update(b"\0");
    hasher.update(&index.to_le_bytes());
    let digest = hasher.finalize();
    let raw = u64::from_le_bytes([
        digest[0], digest[1], digest[2], digest[3], digest[4], digest[5], digest[6], digest[7],
    ]);
    let span_u128 = (max_v as i128 - min_v as i128) as u128 + 1;
    let offset = (raw as u128 % span_u128) as i128;
    (min_v as i128 + offset) as i64
}

/// Convert a pure-integer `serde_json::Value` into a Lua `Value`, strictly rejecting any floats!
pub fn json_to_lua_value(lua: &Lua, v: &JsonValue) -> Result<Value, LuaHostError> {
    match v {
        JsonValue::Null => Ok(Value::Nil),
        JsonValue::Bool(b) => Ok(Value::Boolean(*b)),
        JsonValue::Number(n) => {
            if let Some(i) = n.as_i64() {
                Ok(Value::Integer(i))
            } else if let Some(u) = n.as_u64().and_then(|x| i64::try_from(x).ok()) {
                Ok(Value::Integer(u))
            } else {
                Err(LuaHostError::Lua(format!(
                    "non-i64 or float JSON number rejected in Lua boundary: {n}"
                )))
            }
        }
        JsonValue::String(s) => Ok(Value::String(
            lua.create_string(s)
                .map_err(|e| LuaHostError::Lua(e.to_string()))?,
        )),
        JsonValue::Array(arr) => {
            let tbl = lua
                .create_table_with_capacity(arr.len(), 0)
                .map_err(|e| LuaHostError::Lua(e.to_string()))?;
            for (i, item) in arr.iter().enumerate() {
                let lv = json_to_lua_value(lua, item)?;
                tbl.raw_set((i + 1) as i64, lv)
                    .map_err(|e| LuaHostError::Lua(e.to_string()))?;
            }
            Ok(Value::Table(tbl))
        }
        JsonValue::Object(map) => {
            let tbl = lua
                .create_table_with_capacity(0, map.len())
                .map_err(|e| LuaHostError::Lua(e.to_string()))?;
            for (k, val) in map {
                let lv = json_to_lua_value(lua, val)?;
                tbl.raw_set(k.as_str(), lv)
                    .map_err(|e| LuaHostError::Lua(e.to_string()))?;
            }
            Ok(Value::Table(tbl))
        }
    }
}

const MAX_CACHED_LUA_KEY_LEN: usize = 48;
const MAX_CACHED_LUA_KEYS: usize = 4096;
const LUA_KEY_CACHE_SLOTS: usize = 8192; // power-of-two, max load factor 0.50

#[inline]
fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// Deterministic zero-`HashMap` fixed-power-of-two open-addressed string intern cache for
/// hot JSON->Lua field keys (`O(1)` lookup, zero `BTreeMap` `memcmp` tree traversal,
/// never iterated so zero order dependence).
pub struct LuaKeyCache {
    slots: Vec<Option<(u64, Box<str>, mlua::String)>>,
    len: usize,
}

impl LuaKeyCache {
    pub fn new() -> Self {
        Self {
            slots: Vec::new(),
            len: 0,
        }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.len
    }

    #[inline]
    pub fn get(&self, key: &str) -> Option<&mlua::String> {
        if self.slots.is_empty() {
            return None;
        }
        let h = fnv1a_64(key.as_bytes());
        let mask = LUA_KEY_CACHE_SLOTS - 1;
        let mut idx = (h as usize) & mask;
        loop {
            match &self.slots[idx] {
                Some((eh, ek, ev)) => {
                    if *eh == h && ek.as_ref() == key {
                        return Some(ev);
                    }
                    idx = (idx + 1) & mask;
                }
                None => return None,
            }
        }
    }

    #[inline]
    pub fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    pub fn insert(&mut self, key: &str, val: mlua::String) {
        if self.len >= MAX_CACHED_LUA_KEYS {
            return;
        }
        if self.slots.is_empty() {
            self.slots = vec![None; LUA_KEY_CACHE_SLOTS];
        }
        let h = fnv1a_64(key.as_bytes());
        let mask = LUA_KEY_CACHE_SLOTS - 1;
        let mut idx = (h as usize) & mask;
        loop {
            match &mut self.slots[idx] {
                Some((eh, ek, ev)) => {
                    if *eh == h && ek.as_ref() == key {
                        *ev = val;
                        return;
                    }
                    idx = (idx + 1) & mask;
                }
                slot @ None => {
                    *slot = Some((h, key.into(), val));
                    self.len += 1;
                    return;
                }
            }
        }
    }
}

/// Convert a pure-integer `serde_json::Value` into a Lua `Value`, strictly rejecting any floats,
/// while caching short object field-name keys (`<= 48` bytes, up to `4096` entries) as interned
/// `mlua::String` handles in an O(1) deterministic FNV-1a table.
pub fn json_to_lua_value_cached(
    lua: &Lua,
    key_cache: &mut LuaKeyCache,
    v: &JsonValue,
) -> Result<Value, LuaHostError> {
    match v {
        JsonValue::Null => Ok(Value::Nil),
        JsonValue::Bool(b) => Ok(Value::Boolean(*b)),
        JsonValue::Number(n) => {
            if let Some(i) = n.as_i64() {
                Ok(Value::Integer(i))
            } else if let Some(u) = n.as_u64().and_then(|x| i64::try_from(x).ok()) {
                Ok(Value::Integer(u))
            } else {
                Err(LuaHostError::Lua(format!(
                    "non-i64 or float JSON number rejected in Lua boundary: {n}"
                )))
            }
        }
        JsonValue::String(s) => Ok(Value::String(
            lua.create_string(s)
                .map_err(|e| LuaHostError::Lua(e.to_string()))?,
        )),
        JsonValue::Array(arr) => {
            let tbl = lua
                .create_table_with_capacity(arr.len(), 0)
                .map_err(|e| LuaHostError::Lua(e.to_string()))?;
            for (i, item) in arr.iter().enumerate() {
                let lv = json_to_lua_value_cached(lua, key_cache, item)?;
                tbl.raw_set((i + 1) as i64, lv)
                    .map_err(|e| LuaHostError::Lua(e.to_string()))?;
            }
            Ok(Value::Table(tbl))
        }
        JsonValue::Object(map) => {
            let tbl = lua
                .create_table_with_capacity(0, map.len())
                .map_err(|e| LuaHostError::Lua(e.to_string()))?;
            for (k, val) in map {
                let lv = json_to_lua_value_cached(lua, key_cache, val)?;
                if k.len() <= MAX_CACHED_LUA_KEY_LEN {
                    if let Some(cached_str) = key_cache.get(k.as_str()) {
                        tbl.raw_set(cached_str, lv)
                            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
                        continue;
                    }
                    if key_cache.len() < MAX_CACHED_LUA_KEYS {
                        let lua_str = lua
                            .create_string(k.as_str())
                            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
                        tbl.raw_set(&lua_str, lv)
                            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
                        key_cache.insert(k.as_str(), lua_str);
                        continue;
                    }
                }
                tbl.raw_set(k.as_str(), lv)
                    .map_err(|e| LuaHostError::Lua(e.to_string()))?;
            }
            Ok(Value::Table(tbl))
        }
    }
}

/// Helper converting a Lua Value returned from `EXPR` into strongly typed `serde` Rust struct.
pub fn from_lua_value<T: serde::de::DeserializeOwned>(lua: &Lua, val: Value) -> Result<T, LuaHostError> {
    lua.from_value(val)
        .map_err(|e| LuaHostError::Lua(format!("deserialize Lua output failed: {e}")))
}
