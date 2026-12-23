//! SQLite persistence layer (WAL mode) for saves, immutable manual checkpoints,
//! full historical monthly ledgers, event logs, and traditional AI decision traces.

pub mod v2;

use std::fs;
use std::path::Path;

use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use sc_core::state::EventHistoryEntry;
use sc_core::{AiDecision, EconomyLedger, SaveKind, WorldState};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaveSummary {
    pub save_id: String,
    pub save_kind: SaveKind,
    pub preset_id: String,
    pub company_name: String,
    pub date: String,
    pub months_elapsed: u32,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiDecisionRecord {
    pub id: i64,
    pub save_id: String,
    pub game_date: String,
    pub profile: String,
    pub decision: AiDecision,
    pub created_at: String,
}

pub struct Storage {
    conn: Connection,
}

const SCHEMA: &str = r#"
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA foreign_keys = ON;
PRAGMA busy_timeout = 5000;

CREATE TABLE IF NOT EXISTS saves (
    save_id TEXT PRIMARY KEY,
    save_kind TEXT NOT NULL,
    preset_id TEXT NOT NULL,
    company_name TEXT NOT NULL,
    game_date TEXT NOT NULL,
    months_elapsed INTEGER NOT NULL,
    state_json TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS ledgers (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    save_id TEXT NOT NULL,
    game_date TEXT NOT NULL,
    month_index INTEGER NOT NULL,
    ledger_json TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_ledgers_save_month ON ledgers(save_id, month_index DESC);

CREATE TABLE IF NOT EXISTS event_history (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    save_id TEXT NOT NULL,
    instance_id TEXT NOT NULL,
    event_id TEXT NOT NULL,
    game_date TEXT NOT NULL,
    option_id TEXT NOT NULL,
    outcome TEXT NOT NULL,
    entry_json TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_events_save ON event_history(save_id, id DESC);

CREATE TABLE IF NOT EXISTS ai_decisions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    save_id TEXT NOT NULL,
    game_date TEXT NOT NULL,
    profile TEXT NOT NULL,
    decision_json TEXT NOT NULL,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_ai_save ON ai_decisions(save_id, id DESC);
"#;

fn now_iso() -> String {
    Utc::now().to_rfc3339()
}

fn kind_str(kind: SaveKind) -> &'static str {
    match kind {
        SaveKind::Active => "active",
        SaveKind::Manual => "manual",
    }
}

fn parse_kind(s: &str) -> SaveKind {
    if s == "manual" {
        SaveKind::Manual
    } else {
        SaveKind::Active
    }
}

impl Storage {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StorageError> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let conn = Connection::open(path)?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self { conn })
    }

    pub fn open_in_memory() -> Result<Self, StorageError> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self { conn })
    }

    pub fn list_saves(&self) -> Result<Vec<SaveSummary>, StorageError> {
        let mut stmt = self.conn.prepare(
            "SELECT save_id, save_kind, preset_id, company_name, game_date, months_elapsed, updated_at
             FROM saves ORDER BY updated_at DESC, rowid DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(SaveSummary {
                save_id: r.get(0)?,
                save_kind: parse_kind(&r.get::<_, String>(1)?),
                preset_id: r.get(2)?,
                company_name: r.get(3)?,
                date: r.get(4)?,
                months_elapsed: r.get(5)?,
                updated_at: r.get(6)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn load_save(&self, save_id: &str) -> Result<WorldState, StorageError> {
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT state_json FROM saves WHERE save_id = ?",
                params![save_id],
                |r| r.get(0),
            )
            .optional()?;
        let Some(json) = raw else {
            return Err(StorageError::NotFound(save_id.to_string()));
        };
        Ok(serde_json::from_str(&json)?)
    }

    pub fn create_save(&mut self, state: &WorldState) -> Result<(), StorageError> {
        let ts = now_iso();
        let json = serde_json::to_string(state)?;
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO saves(save_id, save_kind, preset_id, company_name, game_date, months_elapsed, state_json, created_at, updated_at)
             VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                state.save_id,
                kind_str(state.save_kind),
                state.preset_id,
                state.company_name,
                state.date,
                state.months_elapsed,
                json,
                ts,
                ts
            ],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Create an immutable manual snapshot (copying historical ledgers & event logs).
    pub fn create_checkpoint(&mut self, source_save_id: &str) -> Result<WorldState, StorageError> {
        let mut snapshot = self.load_save(source_save_id)?;
        let new_id = Uuid::new_v4().simple().to_string();
        snapshot.save_id = new_id.clone();
        snapshot.save_kind = SaveKind::Manual;
        let json = serde_json::to_string(&snapshot)?;
        let ts = now_iso();

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO saves(save_id, save_kind, preset_id, company_name, game_date, months_elapsed, state_json, created_at, updated_at)
             VALUES(?, 'manual', ?, ?, ?, ?, ?, ?, ?)",
            params![
                snapshot.save_id,
                snapshot.preset_id,
                snapshot.company_name,
                snapshot.date,
                snapshot.months_elapsed,
                json,
                ts,
                ts
            ],
        )?;
        tx.execute(
            "INSERT INTO ledgers(save_id, game_date, month_index, ledger_json)
             SELECT ?, game_date, month_index, ledger_json FROM ledgers WHERE save_id = ? ORDER BY id ASC",
            params![new_id, source_save_id],
        )?;
        tx.execute(
            "INSERT INTO event_history(save_id, instance_id, event_id, game_date, option_id, outcome, entry_json)
             SELECT ?, instance_id, event_id, game_date, option_id, outcome, entry_json FROM event_history WHERE save_id = ? ORDER BY id ASC",
            params![new_id, source_save_id],
        )?;
        tx.commit()?;
        Ok(snapshot)
    }

    /// Atomically commit a mutated state. If `original_save_id` was an immutable manual snapshot,
    /// automatically forks into a brand new `active` save while preserving the manual checkpoint.
    pub fn commit_transition(
        &mut self,
        original_save_id: &str,
        mut next_state: WorldState,
        settled_ledgers: &[EconomyLedger],
        resolved_events: &[EventHistoryEntry],
        ai_decisions: &[(String, AiDecision)],
    ) -> Result<WorldState, StorageError> {
        let ts = now_iso();
        let forked = next_state.save_kind == SaveKind::Manual;
        if forked {
            next_state.save_id = Uuid::new_v4().simple().to_string();
            next_state.save_kind = SaveKind::Active;
        }
        let json = serde_json::to_string(&next_state)?;
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;

        if forked {
            tx.execute(
                "INSERT INTO saves(save_id, save_kind, preset_id, company_name, game_date, months_elapsed, state_json, created_at, updated_at)
                 VALUES(?, 'active', ?, ?, ?, ?, ?, ?, ?)",
                params![
                    next_state.save_id,
                    next_state.preset_id,
                    next_state.company_name,
                    next_state.date,
                    next_state.months_elapsed,
                    json,
                    ts,
                    ts
                ],
            )?;
            tx.execute(
                "INSERT INTO ledgers(save_id, game_date, month_index, ledger_json)
                 SELECT ?, game_date, month_index, ledger_json FROM ledgers WHERE save_id = ? ORDER BY id ASC",
                params![next_state.save_id, original_save_id],
            )?;
            tx.execute(
                "INSERT INTO event_history(save_id, instance_id, event_id, game_date, option_id, outcome, entry_json)
                 SELECT ?, instance_id, event_id, game_date, option_id, outcome, entry_json FROM event_history WHERE save_id = ? ORDER BY id ASC",
                params![next_state.save_id, original_save_id],
            )?;
        } else {
            let affected = tx.execute(
                "UPDATE saves SET game_date = ?, months_elapsed = ?, state_json = ?, updated_at = ?
                 WHERE save_id = ?",
                params![
                    next_state.date,
                    next_state.months_elapsed,
                    json,
                    ts,
                    next_state.save_id
                ],
            )?;
            if affected == 0 {
                return Err(StorageError::NotFound(original_save_id.to_string()));
            }
        }

        let base_month = next_state
            .months_elapsed
            .saturating_sub(settled_ledgers.len() as u32);
        for (i, ledger) in settled_ledgers.iter().enumerate() {
            let month_idx = base_month + (i as u32) + 1;
            let date = ledger.date.as_deref().unwrap_or(&next_state.date);
            tx.execute(
                "INSERT INTO ledgers(save_id, game_date, month_index, ledger_json) VALUES(?, ?, ?, ?)",
                params![
                    next_state.save_id,
                    date,
                    month_idx,
                    serde_json::to_string(ledger)?
                ],
            )?;
        }

        for ev in resolved_events {
            tx.execute(
                "INSERT INTO event_history(save_id, instance_id, event_id, game_date, option_id, outcome, entry_json)
                 VALUES(?, ?, ?, ?, ?, ?, ?)",
                params![
                    next_state.save_id,
                    ev.instance_id,
                    ev.id,
                    ev.date,
                    ev.option_id,
                    ev.outcome,
                    serde_json::to_string(ev)?
                ],
            )?;
        }

        for (game_date, decision) in ai_decisions {
            tx.execute(
                "INSERT INTO ai_decisions(save_id, game_date, profile, decision_json, created_at)
                 VALUES(?, ?, ?, ?, ?)",
                params![
                    next_state.save_id,
                    game_date,
                    decision.profile,
                    serde_json::to_string(decision)?,
                    ts
                ],
            )?;
        }

        tx.commit()?;
        Ok(next_state)
    }

    pub fn delete_save(&mut self, save_id: &str) -> Result<(), StorageError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let affected = tx.execute("DELETE FROM saves WHERE save_id = ?", params![save_id])?;
        if affected == 0 {
            return Err(StorageError::NotFound(save_id.to_string()));
        }
        tx.execute("DELETE FROM ledgers WHERE save_id = ?", params![save_id])?;
        tx.execute(
            "DELETE FROM event_history WHERE save_id = ?",
            params![save_id],
        )?;
        tx.execute(
            "DELETE FROM ai_decisions WHERE save_id = ?",
            params![save_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn list_ledgers(
        &self,
        save_id: &str,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<EconomyLedger>, StorageError> {
        let mut stmt = self.conn.prepare(
            "SELECT ledger_json FROM ledgers WHERE save_id = ? ORDER BY month_index DESC, id DESC LIMIT ? OFFSET ?",
        )?;
        let rows = stmt.query_map(params![save_id, limit.min(240), offset], |r| {
            r.get::<_, String>(0)
        })?;
        let mut result = Vec::new();
        for raw in rows {
            result.push(serde_json::from_str(&raw?)?);
        }
        Ok(result)
    }

    pub fn list_ai_decisions(
        &self,
        save_id: &str,
        limit: u32,
    ) -> Result<Vec<AiDecisionRecord>, StorageError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, save_id, game_date, profile, decision_json, created_at
             FROM ai_decisions WHERE save_id = ? ORDER BY id DESC LIMIT ?",
        )?;
        let rows = stmt.query_map(params![save_id, limit.min(100)], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
            ))
        })?;
        let mut result = Vec::new();
        for row in rows {
            let (id, sid, game_date, profile, json, created_at) = row?;
            result.push(AiDecisionRecord {
                id,
                save_id: sid,
                game_date,
                profile,
                decision: serde_json::from_str(&json)?,
                created_at,
            });
        }
        Ok(result)
    }
}
