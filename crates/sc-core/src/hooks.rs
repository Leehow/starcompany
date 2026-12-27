//! Core simulation error boundary for StarCompany V2 pure-integer kernel.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("{0}")]
    InvalidAction(String),
    #[error("存在待决事件，请先处理事件后再推进时间")]
    EventPending,
    #[error("脚本执行失败: {0}")]
    Script(String),
}
