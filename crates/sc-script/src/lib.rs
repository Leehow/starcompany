//! V2 Lua 5.4.7 & pure-integer JSON bundle loader facade (`sc-v2-data` + `sc-v2-lua`).

pub mod v2;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum ScriptHostError {
    #[error("脚本目录 I/O 错误: {0}")]
    Io(#[from] std::io::Error),
    #[error("Lua 脚本错误: {0}")]
    Lua(String),
}
