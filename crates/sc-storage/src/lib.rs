//! SQLite persistence layer (WAL mode) for StarCompany V2 authoritative rooms, snapshots, command logs, and bundle archives.

pub mod v2;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("数据库 I/O 错误: {0}")]
    Io(#[from] std::io::Error),
    #[error("SQLite 错误: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("序列化存档错误: {0}")]
    Json(#[from] serde_json::Error),
    #[error("找不到指定存档: {0}")]
    NotFound(String),
}
