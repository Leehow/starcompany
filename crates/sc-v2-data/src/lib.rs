//! StarCompany V2 Layer-1 Pure-Integer Data Compiler, Multi-Mod Merger & Bottom-Layer Math/LUT Operators.
//!
//! Strict architectural invariants:
//! - ZERO `f32`/`f64`, ZERO `HashMap`/`HashSet`, ZERO dependency on `sc-core`, `sc-data`, or `mlua`.
//! - Single source of truth for all V2 static numbers (`data/v2/`).

use thiserror::Error;

pub mod hash;
pub mod json_gate;
pub mod merge;
pub mod ops;
pub mod types;

#[derive(Debug, Error)]
pub enum DataCompileError {
    #[error("IO error at `{path}`: {message}")]
    Io { path: String, message: String },

    #[error("JSON integer gate rejected `{file}` at `{pointer}`: {message}")]
    JsonGate {
        file: String,
        pointer: String,
        message: String,
    },

    #[error("Mod merge conflict at `{file}` ({pointer}): {message}")]
    MergeConflict {
        file: String,
        pointer: String,
        message: String,
    },

    #[error("Data validation error at `{file}` ({pointer}): {message}")]
    Validation {
        file: String,
        pointer: String,
        message: String,
    },

    #[error("LUT bake failed for `{name}`: {message}")]
    LutBake { name: String, message: String },

    #[error("Hot-reload structural incompatibility: {message}")]
    HotReloadIncompatible { message: String },
}
