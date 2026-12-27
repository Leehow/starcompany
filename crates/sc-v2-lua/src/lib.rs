//! StarCompany V2 Layer-2 Deterministic Lua 5.4.7 Sandbox, Bytecode Gate & Formula LUT Baker.
//!
//! Depends ONLY on `sc-v2-data` + `mlua` (ZERO dependency on `sc-core`!).

use thiserror::Error;

pub mod bytecode_gate;
pub mod cosmos;
pub mod host;
pub mod sandbox;

#[derive(Debug, Error)]
pub enum LuaHostError {
    #[error("Lua 5.4 bytecode gate rejected `{script}`: {message}")]
    BytecodeRejected { script: String, message: String },

    #[error("Lua runtime error: {0}")]
    Lua(String),

    #[error("Missing required V2 Lua script `{0}`")]
    MissingScript(String),

    #[error(transparent)]
    Data(#[from] sc_v2_data::DataCompileError),
}
