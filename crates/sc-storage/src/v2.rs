//! SQLite persistence layer (WAL mode) for StarCompany V2 multiplayer rooms,
//! atomic monthly snapshots, append-only deterministic command logs, and fault audit records.

use std::fs;
use std::path::Path;

use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use sc_core::v2::types::{CommandEnvelope, CommandReceipt, Seat, SeatCommand, WorldV2};
use serde::{Deserialize, Serialize};

use crate::StorageError;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct V2RoomAuthMeta {
    pub room_id: String,
    pub name: String,
    pub map_seed: String,
    pub lord_token: String,
    pub corp_token: String,
    pub clock_mode: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct V2RoomSummary {
    pub room_id: String,
    pub name: String,
    pub map_seed: String,
    pub schema_version: u32,
    pub latest_month: u32,
    pub last_applied_seq: u64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct V2CmdLogEntry {
    pub room_id: String,
    pub server_seq: u64,
    pub day: u64,
    pub seat: Seat,
    pub nonce: u64,
    pub status: String,
    pub cmd: SeatCommand,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct V2AuditIncident {
    pub id: i64,
    pub room_id: String,
    pub day: u64,
    pub reason: String,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedRoomEpochRow {
    pub epoch_seq: u64,
    pub effective_day: u64,
    pub bundle_hash: String,
    pub data_hash: String,
    pub script_hash: String,
    pub mod_stack_json: String,
    pub created_at: String,
}

pub struct V2Store {
    conn: Connection,
}

const SCHEMA_V2: &str = r#"
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA foreign_keys = ON;
PRAGMA busy_timeout = 5000;

CREATE TABLE IF NOT EXISTS v2_rooms (
    room_id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    map_seed TEXT NOT NULL,
    schema_version INTEGER NOT NULL,
    lord_token TEXT NOT NULL DEFAULT '',
    corp_token TEXT NOT NULL DEFAULT '',
    clock_mode TEXT NOT NULL DEFAULT 'coop_flexible',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS v2_snapshots (
    room_id TEXT NOT NULL,
    month_index INTEGER NOT NULL,
    last_applied_seq INTEGER NOT NULL,
    checkpoint_seq INTEGER NOT NULL DEFAULT 0,
    state_json TEXT NOT NULL,
    PRIMARY KEY (room_id, month_index)
);
CREATE INDEX IF NOT EXISTS idx_v2_snapshots_room_month
    ON v2_snapshots(room_id, month_index DESC);

CREATE TABLE IF NOT EXISTS v2_live_state (
    room_id TEXT PRIMARY KEY,
    day INTEGER NOT NULL,
    last_applied_seq INTEGER NOT NULL,
    checkpoint_seq INTEGER NOT NULL DEFAULT 0,
    state_json TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS v2_bundle_blobs (
    bundle_hash TEXT PRIMARY KEY,
    compression TEXT NOT NULL DEFAULT 'none',
    blob_json TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS v2_room_epochs (
    room_id TEXT NOT NULL,
    epoch_seq INTEGER NOT NULL,
    effective_day INTEGER NOT NULL,
    bundle_hash TEXT NOT NULL,
    data_hash TEXT NOT NULL,
    script_hash TEXT NOT NULL,
    mod_stack_json TEXT NOT NULL,
    created_at TEXT NOT NULL,
    PRIMARY KEY (room_id, epoch_seq)
);
CREATE INDEX IF NOT EXISTS idx_v2_room_epochs_room
    ON v2_room_epochs(room_id, epoch_seq DESC);

CREATE TABLE IF NOT EXISTS v2_cmd_log (
    room_id TEXT NOT NULL,
    server_seq INTEGER NOT NULL,
    day INTEGER NOT NULL,
    seat_json TEXT NOT NULL,
    nonce INTEGER NOT NULL,
    status TEXT NOT NULL,
    cmd_json TEXT NOT NULL,
    message TEXT NOT NULL,
    PRIMARY KEY (room_id, server_seq)
);
CREATE INDEX IF NOT EXISTS idx_v2_cmd_log_room_day
    ON v2_cmd_log(room_id, day, server_seq);
CREATE UNIQUE INDEX IF NOT EXISTS idx_v2_cmd_log_idempotent
    ON v2_cmd_log(room_id, seat_json, nonce);

CREATE TABLE IF NOT EXISTS v2_audit_incidents (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    room_id TEXT NOT NULL,
    day INTEGER NOT NULL,
    reason TEXT NOT NULL,
    state_json TEXT NOT NULL,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_v2_audit_incidents_room
    ON v2_audit_incidents(room_id, id DESC);
"#;

fn now_iso() -> String {
    Utc::now().to_rfc3339()
}

fn non_neg_u64(v: i64) -> u64 {
    if v < 0 {
        0
    } else {
        v as u64
    }
}

fn non_neg_u32(v: i64) -> u32 {
    if v < 0 {
        0
    } else {
        u32::try_from(v).unwrap_or(u32::MAX)
    }
}

fn ensure_v2_room_auth_columns(conn: &Connection) -> Result<(), StorageError> {
    for stmt in [
        "ALTER TABLE v2_rooms ADD COLUMN lord_token TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE v2_rooms ADD COLUMN corp_token TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE v2_rooms ADD COLUMN clock_mode TEXT NOT NULL DEFAULT 'coop_flexible'",
        "ALTER TABLE v2_snapshots ADD COLUMN checkpoint_seq INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE v2_live_state ADD COLUMN checkpoint_seq INTEGER NOT NULL DEFAULT 0",
    ] {
        if let Err(err) = conn.execute(stmt, []) {
            let msg = err.to_string().to_lowercase();
            if !msg.contains("duplicate column") {
                return Err(err.into());
            }
        }
    }
    Ok(())
}

impl V2Store {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StorageError> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let conn = Connection::open(path)?;
        conn.execute_batch(SCHEMA_V2)?;
        ensure_v2_room_auth_columns(&conn)?;
        Ok(Self { conn })
    }

    pub fn open_in_memory() -> Result<Self, StorageError> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(SCHEMA_V2)?;
        ensure_v2_room_auth_columns(&conn)?;
        Ok(Self { conn })
    }

    /// Persist room seat tokens and clock mode so rooms & player sessions survive server restarts.
    pub fn save_room_auth(
        &mut self,
        room_id: &str,
        lord_token: &str,
        corp_token: &str,
        clock_mode: &str,
    ) -> Result<(), StorageError> {
        let ts = now_iso();
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "UPDATE v2_rooms
             SET lord_token = ?1, corp_token = ?2, clock_mode = ?3, updated_at = ?4
             WHERE room_id = ?5",
            params![lord_token, corp_token, clock_mode, ts, room_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// List all persisted V2 rooms with their stored seat tokens & clock mode for boot-time restoration.
    pub fn list_rooms_for_restore(&self) -> Result<Vec<V2RoomAuthMeta>, StorageError> {
        let mut stmt = self.conn.prepare(
            "SELECT room_id, name, map_seed, lord_token, corp_token, clock_mode
             FROM v2_rooms
             ORDER BY updated_at DESC, room_id DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(V2RoomAuthMeta {
                room_id: r.get(0)?,
                name: r.get(1)?,
                map_seed: r.get(2)?,
                lord_token: r.get(3)?,
                corp_token: r.get(4)?,
                clock_mode: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Atomically upsert room metadata and the verified monthly snapshot
    /// (`month_index` + `last_applied_seq` + `state_json`) in a single IMMEDIATE transaction.
    pub fn save_snapshot_atomic(
        &mut self,
        world: &WorldV2,
        room_name: &str,
    ) -> Result<(), StorageError> {
        let ts = now_iso();
        let month_index = world.clock.month_index();
        let last_applied_seq = world.last_applied_seq;
        let state_json = serde_json::to_string(world)?;

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;

        tx.execute(
            "INSERT INTO v2_rooms(room_id, name, map_seed, schema_version, created_at, updated_at)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(room_id) DO UPDATE SET
                name = excluded.name,
                map_seed = excluded.map_seed,
                schema_version = excluded.schema_version,
                updated_at = excluded.updated_at",
            params![
                world.room_id,
                room_name,
                world.map_seed,
                i64::from(world.schema_version),
                ts,
                ts,
            ],
        )?;

        tx.execute(
            "INSERT INTO v2_snapshots(room_id, month_index, last_applied_seq, checkpoint_seq, state_json)
             VALUES(?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(room_id, month_index) DO UPDATE SET
                last_applied_seq = excluded.last_applied_seq,
                checkpoint_seq = excluded.checkpoint_seq,
                state_json = excluded.state_json",
            params![
                world.room_id,
                i64::from(month_index),
                last_applied_seq as i64,
                (world.clock.day.saturating_add(world.script_epoch)) as i64,
                state_json,
            ],
        )?;

        tx.commit()?;
        Ok(())
    }

    /// Persist the exact current live world state ("走到哪存到哪") atomically without touching
    /// the verified monthly checkpoint archive in `v2_snapshots` (which remains reserved for rollback).
    pub fn save_live_state_atomic(
        &mut self,
        world: &WorldV2,
        room_name: &str,
    ) -> Result<(), StorageError> {
        let ts = now_iso();
        let state_json = serde_json::to_string(world)?;
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO v2_rooms(room_id, name, map_seed, schema_version, created_at, updated_at)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(room_id) DO UPDATE SET
                name = excluded.name,
                map_seed = excluded.map_seed,
                schema_version = excluded.schema_version,
                updated_at = excluded.updated_at",
            params![
                world.room_id,
                room_name,
                world.map_seed,
                i64::from(world.schema_version),
                ts,
                ts,
            ],
        )?;
        tx.execute(
            "INSERT INTO v2_live_state(room_id, day, last_applied_seq, checkpoint_seq, state_json, updated_at)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(room_id) DO UPDATE SET
                day = excluded.day,
                last_applied_seq = excluded.last_applied_seq,
                checkpoint_seq = v2_live_state.checkpoint_seq + 1,
                state_json = excluded.state_json,
                updated_at = excluded.updated_at",
            params![
                world.room_id,
                world.clock.day as i64,
                world.last_applied_seq as i64,
                1i64,
                state_json,
                ts,
            ],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Atomically persist live world state + content-addressed `v2_bundle_blobs` + `v2_room_epochs`
    /// in ONE `IMMEDIATE` transaction (`06_final_design.md §3.3` hot-reload & replay closure!).
    pub fn save_live_state_with_bundle_atomic(
        &mut self,
        world: &WorldV2,
        room_name: &str,
        bundle: &sc_v2_data::types::CompiledV2Data,
    ) -> Result<(), StorageError> {
        let ts = now_iso();
        let state_json = serde_json::to_string(world)?;
        let archive_blob = bundle.to_archive_blob();
        let blob_json = serde_json::to_string(&archive_blob)?;
        let mod_stack_json = serde_json::to_string(&bundle.mod_stack)?;
        let epoch_seq = world.script_epoch.max(1) as i64;

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO v2_rooms(room_id, name, map_seed, schema_version, created_at, updated_at)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(room_id) DO UPDATE SET
                name = excluded.name,
                map_seed = excluded.map_seed,
                schema_version = excluded.schema_version,
                updated_at = excluded.updated_at",
            params![
                world.room_id,
                room_name,
                world.map_seed,
                i64::from(world.schema_version),
                ts,
                ts,
            ],
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO v2_bundle_blobs(bundle_hash, compression, blob_json, created_at)
             VALUES(?1, 'none', ?2, ?3)",
            params![bundle.bundle_hash, blob_json, ts],
        )?;
        tx.execute(
            "INSERT INTO v2_room_epochs(
                room_id, epoch_seq, effective_day, bundle_hash, data_hash, script_hash, mod_stack_json, created_at
             ) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(room_id, epoch_seq) DO UPDATE SET
                effective_day = excluded.effective_day,
                bundle_hash = excluded.bundle_hash,
                data_hash = excluded.data_hash,
                script_hash = excluded.script_hash,
                mod_stack_json = excluded.mod_stack_json",
            params![
                world.room_id,
                epoch_seq,
                world.clock.day as i64,
                bundle.bundle_hash,
                bundle.data_hash,
                bundle.script_hash,
                mod_stack_json,
                ts,
            ],
        )?;
        tx.execute(
            "INSERT INTO v2_live_state(room_id, day, last_applied_seq, checkpoint_seq, state_json, updated_at)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(room_id) DO UPDATE SET
                day = excluded.day,
                last_applied_seq = excluded.last_applied_seq,
                checkpoint_seq = v2_live_state.checkpoint_seq + 1,
                state_json = excluded.state_json,
                updated_at = excluded.updated_at",
            params![
                world.room_id,
                world.clock.day as i64,
                world.last_applied_seq as i64,
                1i64,
                state_json,
                ts,
            ],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Exact pre-existing `v2_room_epochs` row snapshot so an aborted Phase-1 stage
    /// restores `(room_id, staged_epoch_seq)` byte-for-byte without touching any other epoch!
    pub fn get_room_epoch_row(
        &self,
        room_id: &str,
        epoch_seq: u64,
    ) -> Result<Option<SavedRoomEpochRow>, StorageError> {
        self.conn
            .query_row(
                "SELECT epoch_seq, effective_day, bundle_hash, data_hash, script_hash, mod_stack_json, created_at
                 FROM v2_room_epochs
                 WHERE room_id = ?1 AND epoch_seq = ?2",
                params![room_id, epoch_seq as i64],
                |r| {
                    Ok(SavedRoomEpochRow {
                        epoch_seq: non_neg_u64(r.get::<_, i64>(0)?),
                        effective_day: non_neg_u64(r.get::<_, i64>(1)?),
                        bundle_hash: r.get(2)?,
                        data_hash: r.get(3)?,
                        script_hash: r.get(4)?,
                        mod_stack_json: r.get(5)?,
                        created_at: r.get(6)?,
                    })
                },
            )
            .optional()
            .map_err(StorageError::from)
    }

    pub fn has_bundle_blob(&self, bundle_hash: &str) -> Result<bool, StorageError> {
        let found: Option<i64> = self
            .conn
            .query_row(
                "SELECT 1 FROM v2_bundle_blobs WHERE bundle_hash = ?1",
                params![bundle_hash],
                |r| r.get(0),
            )
            .optional()?;
        Ok(found.is_some())
    }

    /// Atomically undo a Phase-1 staged hot-reload write in ONE `IMMEDIATE` transaction:
    /// restores `v2_live_state` to `prev_world`, restores or deletes ONLY the single row
    /// `(room_id, staged_epoch_seq)` (never touching earlier `prev_epoch` or later accepted epochs
    /// preserved across snapshot rewinds!), and deletes `staged_bundle_hash` only if newly inserted
    /// and unreferenced.
    pub fn rollback_staged_reload_atomic(
        &mut self,
        prev_world: &WorldV2,
        room_name: &str,
        prev_row_at_staged_seq: Option<&SavedRoomEpochRow>,
        staged_epoch_seq: u64,
        staged_bundle_hash: &str,
        had_staged_blob_before: bool,
    ) -> Result<(), StorageError> {
        let ts = now_iso();
        let state_json = serde_json::to_string(prev_world)?;
        let staged_seq_i64 = staged_epoch_seq.max(1) as i64;

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO v2_rooms(room_id, name, map_seed, schema_version, created_at, updated_at)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(room_id) DO UPDATE SET
                name = excluded.name,
                map_seed = excluded.map_seed,
                schema_version = excluded.schema_version,
                updated_at = excluded.updated_at",
            params![
                prev_world.room_id,
                room_name,
                prev_world.map_seed,
                i64::from(prev_world.schema_version),
                ts,
                ts,
            ],
        )?;

        if let Some(old) = prev_row_at_staged_seq {
            tx.execute(
                "INSERT INTO v2_room_epochs(
                    room_id, epoch_seq, effective_day, bundle_hash, data_hash, script_hash, mod_stack_json, created_at
                 ) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(room_id, epoch_seq) DO UPDATE SET
                    effective_day = excluded.effective_day,
                    bundle_hash = excluded.bundle_hash,
                    data_hash = excluded.data_hash,
                    script_hash = excluded.script_hash,
                    mod_stack_json = excluded.mod_stack_json,
                    created_at = excluded.created_at",
                params![
                    prev_world.room_id,
                    old.epoch_seq as i64,
                    old.effective_day as i64,
                    old.bundle_hash,
                    old.data_hash,
                    old.script_hash,
                    old.mod_stack_json,
                    old.created_at,
                ],
            )?;
        } else {
            tx.execute(
                "DELETE FROM v2_room_epochs WHERE room_id = ?1 AND epoch_seq = ?2",
                params![prev_world.room_id, staged_seq_i64],
            )?;
        }

        tx.execute(
            "INSERT INTO v2_live_state(room_id, day, last_applied_seq, checkpoint_seq, state_json, updated_at)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(room_id) DO UPDATE SET
                day = excluded.day,
                last_applied_seq = excluded.last_applied_seq,
                checkpoint_seq = v2_live_state.checkpoint_seq + 1,
                state_json = excluded.state_json,
                updated_at = excluded.updated_at",
            params![
                prev_world.room_id,
                prev_world.clock.day as i64,
                prev_world.last_applied_seq as i64,
                1i64,
                state_json,
                ts,
            ],
        )?;

        if !had_staged_blob_before {
            tx.execute(
                "DELETE FROM v2_bundle_blobs
                 WHERE bundle_hash = ?1
                   AND NOT EXISTS (SELECT 1 FROM v2_room_epochs WHERE bundle_hash = ?1)",
                params![staged_bundle_hash],
            )?;
        }

        tx.commit()?;
        Ok(())
    }

    #[doc(hidden)]
    pub fn exec_raw_sql_for_test(&self, sql: &str) -> Result<(), StorageError> {
        self.conn.execute_batch(sql)?;
        Ok(())
    }

    /// Load a deduplicated content-addressed bundle archive blob by its SHA-256 `bundle_hash`.
    pub fn load_bundle_blob(
        &self,
        bundle_hash: &str,
    ) -> Result<Option<sc_v2_data::types::V2BundleArchiveBlob>, StorageError> {
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT blob_json FROM v2_bundle_blobs WHERE bundle_hash = ?1",
                params![bundle_hash],
                |r| r.get(0),
            )
            .optional()?;
        match raw {
            Some(json) => Ok(Some(serde_json::from_str(&json)?)),
            None => Ok(None),
        }
    }

    /// List recorded hot-reload epochs for a room ordered ascending by `epoch_seq`.
    pub fn list_room_epochs(&self, room_id: &str) -> Result<Vec<(u64, u64, String)>, StorageError> {
        let mut stmt = self.conn.prepare(
            "SELECT epoch_seq, effective_day, bundle_hash
             FROM v2_room_epochs
             WHERE room_id = ?1
             ORDER BY epoch_seq ASC",
        )?;
        let rows = stmt.query_map(params![room_id], |r| {
            Ok((
                non_neg_u64(r.get::<_, i64>(0)?),
                non_neg_u64(r.get::<_, i64>(1)?),
                r.get::<_, String>(2)?,
            ))
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    // The room owns archived epochs and legacy saves without a hash. Defer their
    // migration until the room has bound the corresponding data and baked rules.
    fn decode_world(json: &str) -> Result<WorldV2, StorageError> {
        let mut world: WorldV2 = serde_json::from_str(json)?;
        if world.bundle_hash == sc_v2_data::types::CompiledV2Data::official_base_static().bundle_hash {
            world.bind_official_base();
            sc_core::v2::wild_factions::ensure_alien_ship_deck_states_migrated(&mut world);
        }
        Ok(world)
    }

    /// Load the latest exact live world state persisted for a room (day- and command-accurate).
    pub fn load_live_state(&self, room_id: &str) -> Result<Option<WorldV2>, StorageError> {
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT state_json FROM v2_live_state WHERE room_id = ?1",
                params![room_id],
                |r| r.get(0),
            )
            .optional()?;
        match raw {
            Some(json) => Self::decode_world(&json).map(Some),
            None => Ok(None),
        }
    }

    /// Append a sequenced external command envelope & receipt strictly via `INSERT` (NEVER
    /// silently overwrites existing `server_seq`!) with `(room_id, seat_json, nonce)` idempotency.
    pub fn append_cmd_log(
        &mut self,
        room_id: &str,
        env: &CommandEnvelope,
        receipt: &CommandReceipt,
    ) -> Result<(), StorageError> {
        let seat_json = serde_json::to_string(&env.seat)?;
        let cmd_json = serde_json::to_string(&env.cmd)?;
        let status = if receipt.ok { "applied" } else { "rejected" };
        let ts = now_iso();

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;

        // Idempotent duplicate check on `(room_id, seat_json, nonce)`: if exact same command
        // was already recorded for this nonce, treat as idempotent no-op instead of overwriting!
        let existing_seq: Option<i64> = tx
            .query_row(
                "SELECT server_seq FROM v2_cmd_log
                 WHERE room_id = ?1 AND seat_json = ?2 AND nonce = ?3",
                params![room_id, seat_json, env.nonce as i64],
                |r| r.get(0),
            )
            .optional()?;
        if existing_seq.is_some() {
            tx.commit()?;
            return Ok(());
        }

        // Strict `INSERT` (NEVER `INSERT OR REPLACE`!): any `server_seq` collision fails loudly!
        tx.execute(
            "INSERT INTO v2_cmd_log(
                room_id, server_seq, day, seat_json, nonce, status, cmd_json, message
             ) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                room_id,
                env.server_seq as i64,
                receipt.day as i64,
                seat_json,
                env.nonce as i64,
                status,
                cmd_json,
                receipt.message,
            ],
        )?;

        tx.execute(
            "UPDATE v2_rooms SET updated_at = ?1 WHERE room_id = ?2",
            params![ts, room_id],
        )?;

        tx.commit()?;
        Ok(())
    }

    /// Load the latest verified snapshot for a room (highest `month_index`).
    pub fn load_latest_snapshot(&self, room_id: &str) -> Result<Option<WorldV2>, StorageError> {
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT state_json FROM v2_snapshots
                 WHERE room_id = ?1
                 ORDER BY month_index DESC, last_applied_seq DESC
                 LIMIT 1",
                params![room_id],
                |r| r.get(0),
            )
            .optional()?;
        match raw {
            Some(json) => Self::decode_world(&json).map(Some),
            None => Ok(None),
        }
    }

    /// Load the snapshot stored for a specific `month_index`.
    pub fn load_snapshot_at_month(
        &self,
        room_id: &str,
        month_index: u32,
    ) -> Result<Option<WorldV2>, StorageError> {
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT state_json FROM v2_snapshots
                 WHERE room_id = ?1 AND month_index = ?2",
                params![room_id, i64::from(month_index)],
                |r| r.get(0),
            )
            .optional()?;
        match raw {
            Some(json) => Self::decode_world(&json).map(Some),
            None => Ok(None),
        }
    }

    /// Load the most recent verified snapshot strictly prior to `before_month` (for rollback).
    pub fn load_previous_verified_snapshot(
        &self,
        room_id: &str,
        before_month: u32,
    ) -> Result<Option<WorldV2>, StorageError> {
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT state_json FROM v2_snapshots
                 WHERE room_id = ?1 AND month_index < ?2
                 ORDER BY month_index DESC, last_applied_seq DESC
                 LIMIT 1",
                params![room_id, i64::from(before_month)],
                |r| r.get(0),
            )
            .optional()?;
        match raw {
            Some(json) => Self::decode_world(&json).map(Some),
            None => self.load_latest_snapshot(room_id),
        }
    }

    /// List all persisted V2 rooms ordered by most recently updated first.
    pub fn list_rooms(&self) -> Result<Vec<V2RoomSummary>, StorageError> {
        let mut stmt = self.conn.prepare(
            "SELECT r.room_id,
                    r.name,
                    r.map_seed,
                    r.schema_version,
                    COALESCE(MAX(s.month_index), 0) AS latest_month,
                    COALESCE(MAX(s.last_applied_seq), 0) AS last_applied_seq,
                    r.created_at,
                    r.updated_at
             FROM v2_rooms r
             LEFT JOIN v2_snapshots s ON s.room_id = r.room_id
             GROUP BY r.room_id
             ORDER BY r.updated_at DESC, r.room_id DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(V2RoomSummary {
                room_id: r.get(0)?,
                name: r.get(1)?,
                map_seed: r.get(2)?,
                schema_version: non_neg_u32(r.get::<_, i64>(3)?),
                latest_month: non_neg_u32(r.get::<_, i64>(4)?),
                last_applied_seq: non_neg_u64(r.get::<_, i64>(5)?),
                created_at: r.get(6)?,
                updated_at: r.get(7)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Read sequenced command log entries for deterministic replay from `from_seq` inclusive.
    pub fn list_cmd_log(
        &self,
        room_id: &str,
        from_seq: u64,
        limit: u32,
    ) -> Result<Vec<V2CmdLogEntry>, StorageError> {
        let cap = i64::from(limit.clamp(1, 5000));
        let mut stmt = self.conn.prepare(
            "SELECT room_id, server_seq, day, seat_json, nonce, status, cmd_json, message
             FROM v2_cmd_log
             WHERE room_id = ?1 AND server_seq >= ?2
             ORDER BY server_seq ASC
             LIMIT ?3",
        )?;
        let rows = stmt.query_map(params![room_id, from_seq as i64, cap], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, String>(7)?,
            ))
        })?;

        let mut out = Vec::new();
        for row in rows {
            let (rid, seq, day, seat_json, nonce, status, cmd_json, message) = row?;
            out.push(V2CmdLogEntry {
                room_id: rid,
                server_seq: non_neg_u64(seq),
                day: non_neg_u64(day),
                seat: serde_json::from_str(&seat_json)?,
                nonce: non_neg_u64(nonce),
                status,
                cmd: serde_json::from_str(&cmd_json)?,
                message,
            });
        }
        Ok(out)
    }

    /// Record a fault-containment incident (e.g. ledger invariant violation) without overwriting
    /// verified snapshots in `v2_snapshots`.
    pub fn save_audit_incident(
        &mut self,
        room_id: &str,
        day: u64,
        reason: &str,
        world: &WorldV2,
    ) -> Result<(), StorageError> {
        let ts = now_iso();
        let state_json = serde_json::to_string(world)?;
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO v2_audit_incidents(room_id, day, reason, state_json, created_at)
             VALUES(?1, ?2, ?3, ?4, ?5)",
            params![room_id, day as i64, reason, state_json, ts],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn list_audit_incidents(
        &self,
        room_id: &str,
        limit: u32,
    ) -> Result<Vec<V2AuditIncident>, StorageError> {
        let cap = i64::from(limit.clamp(1, 200));
        let mut stmt = self.conn.prepare(
            "SELECT id, room_id, day, reason, created_at
             FROM v2_audit_incidents
             WHERE room_id = ?1
             ORDER BY id DESC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![room_id, cap], |r| {
            Ok(V2AuditIncident {
                id: r.get(0)?,
                room_id: r.get(1)?,
                day: non_neg_u64(r.get::<_, i64>(2)?),
                reason: r.get(3)?,
                created_at: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use sc_core::v2::ledger::{AssetRegistry, Ledger};
    use sc_core::v2::types::{
        ContractBook, ControllerKind, DualMarketState, GalaxyState, GovernanceBook, IdAllocator,
        ImperialCharter, MapGenReport, PollTaxTier, SimClock, V2RulesConfig, GALAXY_GEN_VERSION,
        V2_SCHEMA_VERSION,
    };

    use super::*;

    fn sample_world(room_id: &str, day: u64, last_applied_seq: u64) -> WorldV2 {
        WorldV2 {
            schema_version: V2_SCHEMA_VERSION,
            room_id: room_id.to_string(),
            map_seed: "seed_test_48".to_string(),
            rng_secret: "secret_never_projected".to_string(),
            ids: IdAllocator::new(),
            clock: SimClock {
                day,
                start_year: 2200,
            },
            player_polity_id: "polity_0".to_string(),
            player_corp_id: "corp_0".to_string(),
            galaxy: GalaxyState {
                systems: BTreeMap::new(),
                planets: BTreeMap::new(),
                deposits: BTreeMap::new(),
                report: MapGenReport {
                    gen_version: GALAXY_GEN_VERSION,
                    map_seed: "seed_test_48".to_string(),
                    map_hash: "0123456789abcdef".to_string(),
                    system_count: 48,
                    empire_count: 4,
                    attempts: 1,
                    used_fallback: false,
                    intersections: 0,
                    connected: true,
                    gini_bp: 120,
                    max_per_res_spread_bp: 450,
                    chokepoint_count: 6,
                    min_capital_hops: 5,
                    spiral_arms: 4,
                    spiral_base_angle_milli: 0,
                    spiral_twist_milli: 2000,
                },
            },
            ledger: Ledger::new(),
            assets: AssetRegistry::default(),
            polities: BTreeMap::new(),
            corps: BTreeMap::new(),
            charter: ImperialCharter::default(),
            governance: GovernanceBook::default(),
            contracts: ContractBook::default(),
            survey_agencies: BTreeMap::new(),
            markets: DualMarketState::default(),
            battles: Vec::new(),
            battle_reports: Vec::new(),
            logs: Vec::new(),
            rules_cfg: V2RulesConfig::default(),
            last_applied_seq,
            internal_sim_seq: 0,
            cosmos_genesis_id: format!("genesis:{room_id}:seed_test_48"),
            cosmic_truth: None,
            law_epoch: 1,
            bundle_hash: sc_v2_data::types::CompiledV2Data::official_base().bundle_hash.clone(),
            script_epoch: 1,
            last_monthly_event_id: None,
            pending_monthly_narrative_briefs: Vec::new(),
            game_over_reason: None,
            daily_lua_calls: 0,
            total_months_settled: (day / 30) as u32,
            lord_tutorial: Default::default(),
            society: Default::default(),
            runtime_data: Some(sc_v2_data::types::CompiledV2Data::official_base()),
            runtime_luts: Some(sc_core::v2::policy_host::official_base_luts()),
        }
    }

    #[test]
    fn snapshot_atomic_roundtrip_and_room_listing() {
        let mut store = V2Store::open_in_memory().unwrap();
        let w0 = sample_world("room_alpha", 0, 0);
        store.save_snapshot_atomic(&w0, "Alpha Sector").unwrap();

        let w1 = sample_world("room_alpha", 30, 12);
        store.save_snapshot_atomic(&w1, "Alpha Sector").unwrap();

        let w2 = sample_world("room_beta", 60, 40);
        store.save_snapshot_atomic(&w2, "Beta Frontier").unwrap();

        let latest = store.load_latest_snapshot("room_alpha").unwrap().unwrap();
        assert_eq!(latest.clock.day, 30);
        assert_eq!(latest.last_applied_seq, 12);
        assert_eq!(latest.rng_secret, "secret_never_projected");

        let m0 = store.load_snapshot_at_month("room_alpha", 0).unwrap().unwrap();
        assert_eq!(m0.clock.day, 0);
        assert_eq!(m0.last_applied_seq, 0);

        let prev = store
            .load_previous_verified_snapshot("room_alpha", 1)
            .unwrap()
            .unwrap();
        assert_eq!(prev.clock.day, 0);

        let missing = store.load_latest_snapshot("room_unknown").unwrap();
        assert!(missing.is_none());

        let rooms = store.list_rooms().unwrap();
        assert_eq!(rooms.len(), 2);
        let alpha = rooms.iter().find(|r| r.room_id == "room_alpha").unwrap();
        assert_eq!(alpha.name, "Alpha Sector");
        assert_eq!(alpha.latest_month, 1);
        assert_eq!(alpha.last_applied_seq, 12);
        assert_eq!(alpha.schema_version, V2_SCHEMA_VERSION);
    }

    #[test]
    fn cmd_log_append_and_replay_order() {
        let mut store = V2Store::open_in_memory().unwrap();
        let w0 = sample_world("room_log", 0, 0);
        store.save_snapshot_atomic(&w0, "Log Room").unwrap();

        let env1 = CommandEnvelope {
            room_id: "room_log".to_string(),
            server_seq: 1,
            seat: Seat::Lord {
                polity_id: "polity_0".to_string(),
            },
            nonce: 100,
            target_day: Some(0),
            cmd: SeatCommand::SetPollTaxTier {
                tier: PollTaxTier::High,
            },
        };
        let rec1 = CommandReceipt {
            server_seq: 1,
            nonce: 100,
            day: 0,
            ok: true,
            message: "税率已更新".to_string(),
        };
        store.append_cmd_log("room_log", &env1, &rec1).unwrap();

        let env2 = CommandEnvelope {
            room_id: "room_log".to_string(),
            server_seq: 2,
            seat: Seat::System,
            nonce: 2,
            target_day: Some(5),
            cmd: SeatCommand::SystemSwitchController {
                seat: Seat::Corp {
                    corp_id: "corp_0".to_string(),
                },
                controller: ControllerKind::Ai {
                    profile: "balanced".to_string(),
                },
                reason: "timed_lease_disconnect_60s".to_string(),
            },
        };
        let rec2 = CommandReceipt {
            server_seq: 2,
            nonce: 2,
            day: 5,
            ok: true,
            message: "AI 已接管".to_string(),
        };
        store.append_cmd_log("room_log", &env2, &rec2).unwrap();

        let entries = store.list_cmd_log("room_log", 1, 100).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].server_seq, 1);
        assert_eq!(entries[0].status, "applied");
        assert_eq!(entries[1].server_seq, 2);
        assert_eq!(entries[1].seat, Seat::System);
        assert_eq!(entries[1].day, 5);

        // Idempotent retry of same `(room_id, seat, nonce)` succeeds as no-op without duplicating.
        store.append_cmd_log("room_log", &env1, &rec1).unwrap();
        assert_eq!(store.list_cmd_log("room_log", 1, 100).unwrap().len(), 2);

        // Conflicting `server_seq` with a brand-new nonce MUST fail loudly (strict INSERT, no silent overwrite!).
        let mut bad_collision = env2.clone();
        bad_collision.server_seq = 1;
        bad_collision.nonce = 9999;
        assert!(store.append_cmd_log("room_log", &bad_collision, &rec2).is_err());

        // Atomic bundle blob + room epoch persistence roundtrip.
        let bundle = sc_v2_data::types::CompiledV2Data::official_base();
        store
            .save_live_state_with_bundle_atomic(&w0, "Log Room", &bundle)
            .unwrap();
        let epochs = store.list_room_epochs("room_log").unwrap();
        assert_eq!(epochs.len(), 1);
        assert_eq!(epochs[0].2, bundle.bundle_hash);
        let blob = store.load_bundle_blob(&bundle.bundle_hash).unwrap().unwrap();
        let restored = sc_v2_data::types::CompiledV2Data::from_archive_blob(&blob).unwrap();
        assert_eq!(restored.bundle_hash, bundle.bundle_hash);
    }

    #[test]
    fn audit_incident_preserves_verified_snapshot_and_wal_mode_works() {
        let tmp_path = std::env::temp_dir().join(format!(
            "sc_v2_wal_test_{}.db",
            uuid::Uuid::new_v4().simple()
        ));
        {
            let mut store = V2Store::open(&tmp_path).unwrap();
            let mode: String = store
                .conn
                .query_row("PRAGMA journal_mode", [], |r| r.get(0))
                .unwrap();
            assert_eq!(mode.to_lowercase(), "wal");

            let good = sample_world("room_fc", 30, 5);
            store.save_snapshot_atomic(&good, "Fault Test").unwrap();

            let bad = sample_world("room_fc", 60, 9);
            store
                .save_audit_incident("room_fc", 60, "I1 residual != 0", &bad)
                .unwrap();

            let latest = store.load_latest_snapshot("room_fc").unwrap().unwrap();
            assert_eq!(latest.clock.day, 30);

            let incidents = store.list_audit_incidents("room_fc", 10).unwrap();
            assert_eq!(incidents.len(), 1);
            assert_eq!(incidents[0].day, 60);
            assert!(incidents[0].reason.contains("I1"));

            store
                .save_room_auth("room_fc", "lord_tok_123", "corp_tok_456", "timed_lease")
                .unwrap();

            // Mid-month live save ("走到哪存到哪") must NOT overwrite the verified month-1 snapshot.
            let mid_month = sample_world("room_fc", 47, 19);
            store
                .save_live_state_atomic(&mid_month, "Fault Test")
                .unwrap();
        }
        {
            let reopened = V2Store::open(&tmp_path).unwrap();
            let restored = reopened.list_rooms_for_restore().unwrap();
            assert_eq!(restored.len(), 1);
            assert_eq!(restored[0].room_id, "room_fc");
            assert_eq!(restored[0].lord_token, "lord_tok_123");
            assert_eq!(restored[0].corp_token, "corp_tok_456");
            assert_eq!(restored[0].clock_mode, "timed_lease");

            let live = reopened.load_live_state("room_fc").unwrap().unwrap();
            assert_eq!(live.clock.day, 47);
            assert_eq!(live.last_applied_seq, 19);
            let verified_snap = reopened.load_latest_snapshot("room_fc").unwrap().unwrap();
            assert_eq!(verified_snap.clock.day, 30);
        }
        let _ = fs::remove_file(&tmp_path);
        let _ = fs::remove_file(format!("{}-wal", tmp_path.display()));
        let _ = fs::remove_file(format!("{}-shm", tmp_path.display()));
    }
}
