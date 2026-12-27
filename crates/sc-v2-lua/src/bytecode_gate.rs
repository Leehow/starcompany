//! Exact Lua 5.4.7 binary chunk (`Function::dump(false)`) recursive `Proto` verifier
//! (`06_final_design.md §3.2`, closing `B3`, `B4`, `C-B3`, `C-B4`).
//!
//! Verified directly against vendored `lua-src-547.0.0` (`lundump.c`, `lopcodes.h`, `ltm.h`):
//! - Rejects ANY float constant `LUA_VNUMFLT (0x13)` in any `Proto::k[]`.
//! - Rejects `OP_LOADF (2)` (catches `10 / 2` constant folding!).
//! - Rejects `OP_SETUPVAL (10)` (catches mutable upvalue closures like `local n = 0; n = n + 1`!).
//! - Rejects `OP_POWK (26)`, `OP_DIVK (27)`, `OP_POW (38)`, `OP_DIV (39)`.
//! - Rejects `OP_MMBIN (46)`, `OP_MMBINI (47)`, `OP_MMBINK (48)` when `C == TM_POW (10)` or `TM_DIV (11)`.

use crate::LuaHostError;

const LUA_SIGNATURE: &[u8; 4] = b"\x1bLua";
const LUAC_VERSION_54: u8 = 0x54;
const LUAC_FORMAT: u8 = 0;
const LUAC_DATA: &[u8; 6] = b"\x19\x93\r\n\x1a\n";

// Constant tags from `lua-src-547.0.0/lobject.h` & `lundump.c`
const LUA_VNIL: u8 = 0x00;
const LUA_VFALSE: u8 = 0x01;
const LUA_VTRUE: u8 = 0x11;
const LUA_VNUMINT: u8 = 0x03;
const LUA_VNUMFLT: u8 = 0x13;
const LUA_VSHRSTR: u8 = 0x04;
const LUA_VLNGSTR: u8 = 0x14;

// Exact opcodes from `lua-src-547.0.0/lopcodes.h`
const OP_LOADF: u32 = 2;
const OP_SETUPVAL: u32 = 10;
const OP_POWK: u32 = 26;
const OP_DIVK: u32 = 27;
const OP_POW: u32 = 38;
const OP_DIV: u32 = 39;
const OP_MMBIN: u32 = 46;
const OP_MMBINI: u32 = 47;
const OP_MMBINK: u32 = 48;

// Exact TMS indices from `lua-src-547.0.0/ltm.h`
const TM_POW: u32 = 10;
const TM_DIV: u32 = 11;

struct ChunkReader<'a> {
    script_name: &'a str,
    bytes: &'a [u8],
    pos: usize,
    size_instruction: usize,
    size_integer: usize,
    size_number: usize,
}

impl<'a> ChunkReader<'a> {
    fn err(&self, msg: impl Into<String>) -> LuaHostError {
        LuaHostError::BytecodeRejected {
            script: self.script_name.to_string(),
            message: msg.into(),
        }
    }

    fn read_byte(&mut self) -> Result<u8, LuaHostError> {
        let b = *self
            .bytes
            .get(self.pos)
            .ok_or_else(|| self.err("truncated Lua 5.4 binary chunk"))?;
        self.pos += 1;
        Ok(b)
    }

    fn read_slice(&mut self, len: usize) -> Result<&'a [u8], LuaHostError> {
        let end = self
            .pos
            .checked_add(len)
            .ok_or_else(|| self.err("chunk slice length overflow"))?;
        let slice = self
            .bytes
            .get(self.pos..end)
            .ok_or_else(|| self.err("truncated Lua 5.4 binary chunk"))?;
        self.pos = end;
        Ok(slice)
    }

    /// Exact `loadUnsigned` from `lua-src-547.0.0/lundump.c` (MSB-first 7-bit varint, bit 7 = terminator).
    fn read_varint(&mut self) -> Result<usize, LuaHostError> {
        let mut x: usize = 0;
        let limit = usize::MAX >> 7;
        loop {
            let b = self.read_byte()?;
            if x >= limit {
                return Err(self.err("varint overflow in Lua 5.4 chunk"));
            }
            x = (x << 7) | ((b & 0x7f) as usize);
            if (b & 0x80) != 0 {
                return Ok(x);
            }
        }
    }

    fn skip_string_n(&mut self) -> Result<(), LuaHostError> {
        let size = self.read_varint()?;
        if size > 0 {
            let _ = self.read_slice(size - 1)?;
        }
        Ok(())
    }

    fn check_header(&mut self) -> Result<(), LuaHostError> {
        if self.read_slice(4)? != LUA_SIGNATURE {
            return Err(self.err("missing Lua binary signature"));
        }
        let ver = self.read_byte()?;
        if ver != LUAC_VERSION_54 {
            return Err(self.err(format!("unsupported Lua bytecode version 0x{ver:02x} (expected 0x54)")));
        }
        let fmt = self.read_byte()?;
        if fmt != LUAC_FORMAT {
            return Err(self.err(format!("unsupported Lua bytecode format {fmt}")));
        }
        if self.read_slice(6)? != LUAC_DATA {
            return Err(self.err("corrupted LUAC_DATA magic"));
        }
        self.size_instruction = self.read_byte()? as usize;
        self.size_integer = self.read_byte()? as usize;
        self.size_number = self.read_byte()? as usize;
        if self.size_instruction != 4 {
            return Err(self.err(format!("unexpected Instruction size {}", self.size_instruction)));
        }
        // Skip LUAC_INT and LUAC_NUM verification constants.
        let _ = self.read_slice(self.size_integer)?;
        let _ = self.read_slice(self.size_number)?;
        // Top-level closure `nupvalues` byte.
        let _nupvalues = self.read_byte()?;
        Ok(())
    }

    fn scan_proto(&mut self, depth: usize) -> Result<(), LuaHostError> {
        if depth > 64 {
            return Err(self.err("Lua nested function depth exceeds 64"));
        }
        // 1. Source, line numbers, params, vararg, maxstacksize
        self.skip_string_n()?;
        let linedefined = self.read_varint()?;
        let _lastlinedefined = self.read_varint()?;
        let _numparams = self.read_byte()?;
        let _is_vararg = self.read_byte()?;
        let _maxstacksize = self.read_byte()?;

        // 2. Instruction stream `code[]`
        let n_code = self.read_varint()?;
        let code_bytes = self.read_slice(n_code * 4)?;
        for pc in 0..n_code {
            let instr = u32::from_le_bytes([
                code_bytes[pc * 4],
                code_bytes[pc * 4 + 1],
                code_bytes[pc * 4 + 2],
                code_bytes[pc * 4 + 3],
            ]);
            let op = instr & 0x7f;
            let c_arg = (instr >> 24) & 0xff;
            match op {
                OP_LOADF => {
                    return Err(self.err(format!(
                        "forbidden floating-point constant instruction OP_LOADF (proto line {linedefined}, pc {pc}); use integer `//` instead of `/`"
                    )));
                }
                OP_SETUPVAL => {
                    return Err(self.err(format!(
                        "forbidden mutable upvalue write OP_SETUPVAL (proto line {linedefined}, pc {pc}); Lua callbacks must be strictly stateless (use WORLD:mod_kv / SetModKv)"
                    )));
                }
                OP_DIV | OP_DIVK => {
                    return Err(self.err(format!(
                        "forbidden float-division opcode OP_DIV/OP_DIVK (proto line {linedefined}, pc {pc}); use integer `//` or `CTX.mul_div_round`"
                    )));
                }
                OP_POW | OP_POWK => {
                    return Err(self.err(format!(
                        "forbidden float-power opcode OP_POW/OP_POWK (proto line {linedefined}, pc {pc}); use `CTX.pow_bp`"
                    )));
                }
                OP_MMBIN | OP_MMBINI | OP_MMBINK if c_arg == TM_DIV || c_arg == TM_POW => {
                    return Err(self.err(format!(
                        "forbidden float metamethod TM_DIV/TM_POW (proto line {linedefined}, pc {pc})"
                    )));
                }
                _ => {}
            }
        }

        // 3. Constants `k[]`
        let n_k = self.read_varint()?;
        for ki in 0..n_k {
            let tag = self.read_byte()?;
            match tag {
                LUA_VNIL | LUA_VFALSE | LUA_VTRUE => {}
                LUA_VNUMINT => {
                    let _ = self.read_slice(self.size_integer)?;
                }
                LUA_VNUMFLT => {
                    let _ = self.read_slice(self.size_number)?;
                    return Err(self.err(format!(
                        "forbidden floating-point constant LUA_VNUMFLT in constant table k[{ki}] (proto line {linedefined})"
                    )));
                }
                LUA_VSHRSTR | LUA_VLNGSTR => {
                    self.skip_string_n()?;
                }
                other => {
                    return Err(self.err(format!(
                        "unknown Lua 5.4 constant tag 0x{other:02x} at k[{ki}]"
                    )));
                }
            }
        }

        // 4. Upvalues
        let n_upvals = self.read_varint()?;
        let _ = self.read_slice(n_upvals * 3)?;

        // 5. Child Protos (recursive!)
        let n_protos = self.read_varint()?;
        for _ in 0..n_protos {
            self.scan_proto(depth + 1)?;
        }

        // 6. Debug section
        let n_lineinfo = self.read_varint()?;
        let _ = self.read_slice(n_lineinfo)?;
        let n_abslineinfo = self.read_varint()?;
        for _ in 0..n_abslineinfo {
            let _pc = self.read_varint()?;
            let _line = self.read_varint()?;
        }
        let n_locvars = self.read_varint()?;
        for _ in 0..n_locvars {
            self.skip_string_n()?;
            let _startpc = self.read_varint()?;
            let _endpc = self.read_varint()?;
        }
        let n_upval_names = self.read_varint()?;
        for _ in 0..n_upval_names {
            self.skip_string_n()?;
        }
        Ok(())
    }
}

/// Verify a Lua 5.4.7 dumped bytecode chunk (`Function::dump(false)`).
pub fn verify_lua54_bytecode(script_name: &str, chunk: &[u8]) -> Result<(), LuaHostError> {
    let mut reader = ChunkReader {
        script_name,
        bytes: chunk,
        pos: 0,
        size_instruction: 4,
        size_integer: 8,
        size_number: 8,
    };
    reader.check_header()?;
    reader.scan_proto(0)?;
    if reader.pos != chunk.len() {
        return Err(reader.err(format!(
            "unparsed trailing bytes in Lua 5.4 chunk ({} != {})",
            reader.pos,
            chunk.len()
        )));
    }
    Ok(())
}
