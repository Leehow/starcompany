//! Authoritative V2 Multiplayer Room Manager & Dedicated OS-Thread Room Actors.
//!
//! Architecture & safety invariants:
//! - Each active room owns its `WorldV2` and `V2Store` exclusively inside a dedicated
//!   OS thread (`std::thread::spawn`), never blocking the Tokio HTTP/WS worker pool.
//! - Zero cross-seat information leakage: `project_seat_view` and `diff_seat_views` run
//!   strictly per-seat with independent revision counters (`lord_rev`, `corp_rev`).
//! - Idempotent command sequencing keyed by `(Seat, nonce)` with monotonic `server_seq`
//!   persisted to SQLite `v2_cmd_log` (including `Seat::System` controller switches).
//! - Fault Containment (Claude m3): any `ledger.verify_invariants()` failure freezes the
//!   room clock, persists an audit incident, emits a critical alert, and rolls back to
//!   the last verified snapshot without panicking.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use sc_core::v2::ai::V2AiWeights;
use sc_core::v2::engine::{
    apply_command, enable_lord_tutorial, new_world_v2_with_bundle,
    step_day_v2_with_host, update_runtime_bundle_v2,
};
use sc_core::v2::policy_host::{PolicyHost, V2LuaPolicyHost};
use sc_core::v2::projection::{diff_seat_views, project_both_seats, SeatView, ViewExplainResponse};
use sc_core::v2::types::{
    fnv1a64, ClockMode, CommandEnvelope, CommandReceipt, ControllerKind, CorpId, GalaxySpec,
    PolityId, Seat, SeatCommand, V2RulesConfig, WorldV2,
};
use sc_storage::v2::V2Store;
use sc_v2_data::ops::lut::BakedLutBank;
use sc_v2_data::types::CompiledV2Data;
use sc_v2_lua::host::V2LuaRuntime;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use tokio::sync::{mpsc, oneshot};

pub const MIN_SPEED: u8 = 1;
pub const MAX_SPEED: u8 = 5;
pub const TIMED_LEASE_PAUSE_MS: u64 = 90_000;
pub const TIMED_LEASE_DISCONNECT_MS: u64 = 60_000;
const MAX_NONCE_CACHE: usize = 8_192;
const MAX_STEP_DAYS: u32 = 360;

// ============================= Helpers =============================

/// Load V2 rules & AI weights from compiled Layer-1 JSON bundle (`data/v2/`).
#[allow(dead_code)]
pub fn load_v2_rules_helper(scripts_dir: &Path) -> Result<(V2RulesConfig, V2AiWeights), String> {
    sc_script::v2::load_v2_rules_from_dir(scripts_dir).map_err(|e| e.to_string())
}

fn generate_secret_hex(bytes_len: usize) -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};

    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let mut out = String::with_capacity(bytes_len * 2);
    let chunks = bytes_len.div_ceil(8);
    for i in 0..chunks {
        let rs = RandomState::new();
        let mut h = rs.build_hasher();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
        h.write_u128(nanos);
        h.write_u64(seq);
        h.write_usize(i);
        let v = h.finish();
        out.push_str(&format!("{v:016x}"));
    }
    out.truncate(bytes_len * 2);
    out
}

fn constant_time_eq(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    if ab.len() != bb.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in ab.iter().zip(bb.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn speed_interval(speed: u8) -> Duration {
    match speed.clamp(MIN_SPEED, MAX_SPEED) {
        1 => Duration::from_millis(1_000),
        2 => Duration::from_millis(500),
        3 => Duration::from_millis(200),
        4 => Duration::from_millis(50),
        _ => Duration::from_millis(10),
    }
}

#[cfg(test)]
pub fn event_triggers_keyframe_slowdown_with_data(
    data: &Arc<CompiledV2Data>,
    event_text: &str,
) -> bool {
    let ctx = serde_json::json!({ "events": [event_text] });
    sc_core::v2::policy_host::eval_data_lua_policy(
        data,
        "ui/tutorials_and_keyframes.lua",
        "should_trigger_keyframe_slowdown",
        &ctx,
    )
    .ok()
    .and_then(|v| v.get("trigger").and_then(Value::as_bool))
    .unwrap_or_else(|| {
        data.ux_and_tutorials
            .critical_keyframe_tags
            .iter()
            .any(|tag| !tag.is_empty() && event_text.contains(tag))
    })
}

#[cfg(test)]
pub fn event_triggers_keyframe_slowdown(event_text: &str) -> bool {
    event_triggers_keyframe_slowdown_with_data(&CompiledV2Data::official_base(), event_text)
}

fn clock_mode_to_str(mode: ClockMode) -> &'static str {
    match mode {
        ClockMode::CoopFlexible => "coop_flexible",
        ClockMode::TimedLease => "timed_lease",
    }
}

fn parse_clock_mode(raw: &str) -> ClockMode {
    match raw.trim().to_ascii_lowercase().as_str() {
        "timed_lease" => ClockMode::TimedLease,
        _ => ClockMode::CoopFlexible,
    }
}

fn open_store(db_path: &Path) -> Result<V2Store, String> {
    if db_path == Path::new(":memory:") {
        V2Store::open_in_memory().map_err(|e| e.to_string())
    } else {
        V2Store::open(db_path).map_err(|e| e.to_string())
    }
}

fn is_lord_ai(world: &WorldV2) -> bool {
    world
        .polities
        .get(&world.player_polity_id)
        .is_some_and(|p| matches!(p.controller, ControllerKind::Ai { .. }))
}

fn is_corp_ai(world: &WorldV2) -> bool {
    world
        .corps
        .get(&world.player_corp_id)
        .is_some_and(|c| matches!(c.controller, ControllerKind::Ai { .. }))
}

fn serialize_view_and_hash(view: &SeatView) -> (Value, String) {
    let val = serde_json::to_value(view).unwrap_or(Value::Null);
    let canonical = serde_json::to_string(&val).unwrap_or_default();
    let hash = format!("{:016x}", fnv1a64(canonical.as_bytes()));
    (val, hash)
}

fn extract_dirty_sections(
    full_view: &Value,
    dirty_sections: &[String],
) -> Option<Map<String, Value>> {
    let obj = full_view.as_object()?;
    let mut map = Map::new();
    for key in dirty_sections {
        let json_key = match key.as_str() {
            "clock" => {
                for name in ["day", "date", "month", "day_of_month", "game_over_reason"] {
                    map.insert(name.into(), obj.get(name)?.clone());
                }
                continue;
            }
            "logs" => "recent_logs",
            "hud_pulse" => "hud_pulse",
            "history_series" => "history_series",
            name => name,
        };
        if let Some(v) = obj.get(json_key) {
            map.insert(json_key.to_string(), v.clone());
        }
    }
    if map.is_empty() && !dirty_sections.is_empty() {
        return None;
    }
    Some(map)
}

// ============================= Public Lobby & Wire DTOs =============================

fn default_room_name() -> String {
    "新星区战局".to_string()
}

fn default_system_count() -> u16 {
    48
}

fn default_empire_count() -> u8 {
    4
}

fn default_lord_name() -> String {
    "星穹帝国".to_string()
}

fn default_corp_name() -> String {
    "星联重工".to_string()
}

fn default_clock_mode() -> ClockMode {
    ClockMode::CoopFlexible
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateRoomReq {
    #[serde(default = "default_room_name")]
    pub name: String,
    #[serde(default)]
    pub map_seed: Option<String>,
    #[serde(default = "default_system_count")]
    pub system_count: u16,
    #[serde(default = "default_empire_count")]
    pub empire_count: u8,
    #[serde(default)]
    pub use_static_test_map: bool,
    #[serde(default = "default_lord_name")]
    pub lord_name: String,
    #[serde(default = "default_corp_name")]
    pub corp_name: String,
    #[serde(default)]
    pub lord_is_ai: bool,
    #[serde(default)]
    pub corp_is_ai: bool,
    #[serde(default)]
    pub lord_tutorial: bool,
    #[serde(default = "default_clock_mode")]
    pub clock_mode: ClockMode,
}

impl Default for CreateRoomReq {
    fn default() -> Self {
        Self {
            name: default_room_name(),
            map_seed: None,
            system_count: default_system_count(),
            empire_count: default_empire_count(),
            use_static_test_map: false,
            lord_name: default_lord_name(),
            corp_name: default_corp_name(),
            lord_is_ai: false,
            corp_is_ai: false,
            lord_tutorial: false,
            clock_mode: default_clock_mode(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateRoomResp {
    pub room_id: String,
    pub name: String,
    pub map_seed: String,
    pub lord_polity_id: PolityId,
    pub corp_id: CorpId,
    pub lord_token: String,
    pub corp_token: String,
    pub clock_mode: ClockMode,
    pub ws_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JoinRoomReq {
    pub room_id: String,
    /// `"lord"` or `"corp"`
    pub role: String,
    /// Optional seat token when reconnecting to a seat already occupied by a human.
    #[serde(default)]
    pub token: Option<String>,
    #[serde(default)]
    pub player_name: Option<String>,
    /// Local co-pilot attach flag (only honored on loopback `127.0.0.1` / `::1` connections
    /// so a local headless CLI agent can sync with an already-open browser on the same seat).
    #[serde(default)]
    pub copilot: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoomCmdReq {
    pub room_id: String,
    pub token: String,
    pub cmd: SeatCommand,
    #[serde(default)]
    pub nonce: Option<u64>,
    #[serde(default)]
    pub target_day: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncCmdResp {
    pub receipt: CommandReceipt,
    pub day: u64,
    pub date: String,
    pub rev: u64,
    pub clock: ClockStatePayload,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoomStepReq {
    pub room_id: String,
    pub token: String,
    #[serde(default = "default_step_one")]
    pub days: u32,
    #[serde(default)]
    pub pause_first: bool,
}

fn default_step_one() -> u32 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncStepResp {
    pub ok: bool,
    pub from_day: u64,
    pub to_day: u64,
    pub date: String,
    pub month_index: u32,
    pub events: Vec<String>,
    pub clock: ClockStatePayload,
    pub game_over_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoomClockReq {
    pub room_id: String,
    pub token: String,
    pub paused: bool,
    #[serde(default = "default_clock_speed")]
    pub speed: u8,
}

fn default_clock_speed() -> u8 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoomToggleAiReq {
    pub room_id: String,
    pub token: String,
    pub enabled: bool,
    /// `"self"` (default) or `"partner"`.
    #[serde(default)]
    pub target: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JoinRoomResp {
    pub room_id: String,
    pub role: String,
    pub seat: Seat,
    pub token: String,
    pub clock_mode: ClockMode,
    pub ws_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoomListItem {
    pub room_id: String,
    pub name: String,
    pub map_seed: String,
    pub day: u64,
    pub date: String,
    pub month_index: u32,
    pub clock_mode: ClockMode,
    pub paused: bool,
    pub effective_speed: u8,
    pub lord_connected: bool,
    pub corp_connected: bool,
    pub lord_is_ai: bool,
    pub corp_is_ai: bool,
    pub frozen_fault: Option<String>,
    pub game_over_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClockStatePayload {
    pub mode: ClockMode,
    pub paused: bool,
    pub effective_speed: u8,
    pub lord_want_paused: bool,
    pub lord_want_speed: u8,
    pub corp_want_paused: bool,
    pub corp_want_speed: u8,
    pub lord_connected: bool,
    pub corp_connected: bool,
    pub lord_is_ai: bool,
    pub corp_is_ai: bool,
    pub lord_pause_lease_secs: u32,
    pub corp_pause_lease_secs: u32,
    pub lord_disconnect_secs_left: Option<u32>,
    pub corp_disconnect_secs_left: Option<u32>,
    pub frozen_fault: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerWsMsg {
    Snapshot {
        rev: u64,
        day: u64,
        date: String,
        seat: Seat,
        clock: ClockStatePayload,
        view: Value,
        view_hash: String,
        #[serde(default)]
        events: Vec<String>,
    },
    Patch {
        base_rev: u64,
        to_rev: u64,
        day: u64,
        date: String,
        dirty_sections: Vec<String>,
        sections: Map<String, Value>,
        events: Vec<String>,
        clock: ClockStatePayload,
        view_hash: String,
    },
    CmdAck {
        receipt: CommandReceipt,
    },
    ClockState {
        clock: ClockStatePayload,
    },
    LuaReloaded {
        revision: u64,
    },
    Pong {
        ts: u64,
    },
    Error {
        code: String,
        message: String,
    },
}

#[derive(Debug, Clone)]
pub struct AuthResolution {
    pub room_id: String,
    pub seat: Seat,
    pub partner_seat: Seat,
    pub session_id: String,
    pub handle: RoomHandle,
}

// ============================= Room Channel Protocol =============================

pub enum RoomMsg {
    Subscribe {
        seat: Seat,
        session_id: String,
        observer: bool,
        tx: mpsc::UnboundedSender<ServerWsMsg>,
        reply: oneshot::Sender<ServerWsMsg>,
    },
    Unsubscribe {
        seat: Seat,
        session_id: String,
    },
    SubmitCmd {
        session_id: String,
        seat: Seat,
        nonce: u64,
        target_day: Option<u64>,
        cmd: SeatCommand,
    },
    SubmitCmdSync {
        seat: Seat,
        nonce: u64,
        target_day: Option<u64>,
        cmd: SeatCommand,
        reply: oneshot::Sender<SyncCmdResp>,
    },
    ClockVote {
        seat: Seat,
        paused: bool,
        speed: u8,
    },
    ClockVoteSync {
        seat: Seat,
        paused: bool,
        speed: u8,
        reply: oneshot::Sender<ClockStatePayload>,
    },
    Explain {
        seat: Seat,
        kind: String,
        id: String,
        reply: oneshot::Sender<Option<ViewExplainResponse>>,
    },
    RequestSnapshot {
        seat: Seat,
        session_id: String,
    },
    ToggleAi {
        target_seat: Seat,
        enabled: bool,
        reason: String,
    },
    ToggleAiSync {
        target_seat: Seat,
        enabled: bool,
        reason: String,
        reply: oneshot::Sender<ClockStatePayload>,
    },
    SwitchController {
        seat: Seat,
        controller: ControllerKind,
        reason: String,
    },
    StepDays {
        session_id: String,
        seat: Seat,
        days: u32,
    },
    StepDaysSync {
        seat: Seat,
        days: u32,
        pause_first: bool,
        reply: oneshot::Sender<Result<SyncStepResp, String>>,
    },
    UpdateRules {
        rules: V2RulesConfig,
        weights: V2AiWeights,
        data: Arc<CompiledV2Data>,
        luts: Arc<BakedLutBank>,
        prep_reply: std::sync::mpsc::SyncSender<Result<(), String>>,
        decision_rx: std::sync::mpsc::Receiver<bool>,
        done_reply: std::sync::mpsc::SyncSender<Result<bool, String>>,
    },
    QuoteShipBuild {
        corp_id: String,
        blueprint_id: String,
        contract_id: Option<String>,
        deployment_mode: Option<String>,
        channel: sc_core::v2::types::JitProcurementChannel,
        reply: oneshot::Sender<sc_core::v2::types::ShipBuildQuoteV2>,
    },
    PreviewShipInteriorRefit {
        seat: Seat,
        ship_id: String,
        cell_fitouts: Option<std::collections::BTreeMap<u8, sc_core::v2::ship_blocks::FitOutKind>>,
        preset_id: Option<String>,
        reply: oneshot::Sender<sc_core::v2::ship_blocks::ShipInteriorRefitPreviewResponse>,
    },
    PreviewSociety {
        seat: Seat,
        cmd: SeatCommand,
        horizon_months: u16,
        reply: oneshot::Sender<Result<sc_core::v2::society::SocietyPreview, String>>,
    },
    PreviewWargearLoadout {
        seat: Seat,
        warrior_id: String,
        slot_items: std::collections::BTreeMap<String, Option<String>>,
        reply: oneshot::Sender<sc_core::v2::vanguard::WargearPreviewResponse>,
    },
    RollbackLastVerified {
        reason: String,
    },
    Shutdown,
}

type PreviewBundle = (Arc<CompiledV2Data>, Arc<BakedLutBank>);

struct RoomSharedSnapshot {
    preview_bundle: PreviewBundle,
    lua_revision: u64,
    day: u64,
    date: String,
    month_index: u32,
    lord_rev: u64,
    corp_rev: u64,
    lord_view: Value,
    lord_hash: String,
    corp_view: Value,
    corp_hash: String,
    corp_state_for_preview: Option<sc_core::v2::types::CorpState>,
    clock: ClockStatePayload,
    game_over_reason: Option<String>,
}

#[derive(Clone)]
pub struct RoomHandle {
    pub room_id: String,
    pub name: String,
    pub map_seed: String,
    pub lord_polity_id: PolityId,
    pub corp_id: CorpId,
    pub clock_mode: ClockMode,
    lord_token: String,
    corp_token: String,
    tx: mpsc::UnboundedSender<RoomMsg>,
    shared: Arc<RwLock<RoomSharedSnapshot>>,
}

impl fmt::Debug for RoomHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RoomHandle")
            .field("room_id", &self.room_id)
            .field("name", &self.name)
            .field("map_seed", &self.map_seed)
            .field("lord_polity_id", &self.lord_polity_id)
            .field("corp_id", &self.corp_id)
            .field("clock_mode", &self.clock_mode)
            .field("lord_token", &"<redacted>")
            .field("corp_token", &"<redacted>")
            .finish()
    }
}

impl RoomHandle {
    pub fn send(&self, msg: RoomMsg) -> Result<(), String> {
        self.tx
            .send(msg)
            .map_err(|_| format!("房间 {} 线程已关闭", self.room_id))
    }

    pub fn lord_seat(&self) -> Seat {
        Seat::Lord {
            polity_id: self.lord_polity_id.clone(),
        }
    }

    pub fn corp_seat(&self) -> Seat {
        Seat::Corp {
            corp_id: self.corp_id.clone(),
        }
    }
}

// ============================= RoomManager =============================

#[derive(Clone)]
struct RulesCache {
    rules: V2RulesConfig,
    weights: V2AiWeights,
    data: Arc<CompiledV2Data>,
    luts: Arc<BakedLutBank>,
    revision: u64,
}

pub struct RoomManager {
    rooms: RwLock<BTreeMap<String, RoomHandle>>,
    db_path: PathBuf,
    scripts_dir: PathBuf,
    rules_cache: RwLock<RulesCache>,
    reload_lock: std::sync::Mutex<()>,
}

impl RoomManager {
    pub fn new(db_path: PathBuf, scripts_dir: PathBuf) -> Self {
        let (data, luts, rules, weights) = sc_script::v2::load_v2_compiled_bundle(&scripts_dir)
            .unwrap_or_else(|err| {
                eprintln!("[room-mgr] 回退至内置官方基线数据包: {err}");
                let base = CompiledV2Data::official_base();
                let luts = sc_core::v2::policy_host::official_base_luts();
                let rules = V2RulesConfig::from_rules_data(&base.rules, 1);
                let weights = V2AiWeights::from_data(&base.ai_weights);
                (base, luts, rules, weights)
            });
        let revision = rules.lua_revision.max(1);
        let mgr = Self {
            rooms: RwLock::new(BTreeMap::new()),
            db_path,
            scripts_dir,
            rules_cache: RwLock::new(RulesCache {
                rules,
                weights,
                data,
                luts,
                revision,
            }),
            reload_lock: std::sync::Mutex::new(()),
        };
        mgr.restore_persisted_rooms();
        mgr
    }

    /// Return current Layer-1/Layer-2 compiled catalog summary for `GET /api/v2/catalog`.
    pub fn catalog_json(&self) -> Value {
        if let Ok(cache) = self.rules_cache.read() {
            let mut val = cache.data.catalog_summary_json();
            if let Some(obj) = val.as_object_mut() {
                obj.insert("lua_revision".to_string(), json!(cache.revision));
                obj.insert("lut_memory_bytes".to_string(), json!(cache.luts.memory_bytes()));
                obj.insert("lut_bake_us".to_string(), json!(cache.luts.bake_us));
            }
            val
        } else {
            json!({ "error": "catalog lock poisoned" })
        }
    }

    /// Rehydrate all verified V2 rooms persisted in SQLite on server startup so restarts
    /// never lose room entrypoints or player seat tokens.
    fn restore_persisted_rooms(&self) {
        let Ok(store) = open_store(&self.db_path) else {
            return;
        };
        let Ok(metas) = store.list_rooms_for_restore() else {
            return;
        };
        let (active_data, active_luts) = {
            let cache = self.rules_cache.read().unwrap_or_else(|err| err.into_inner());
            (cache.data.clone(), cache.luts.clone())
        };
        let mut max_restored_rev: u64 = 0;

        for meta in metas {
            // Prefer exact live state ("走到哪存到哪") if invariant-clean; fall back to latest verified monthly snapshot.
            let live_candidate = store
                .load_live_state(&meta.room_id)
                .ok()
                .flatten()
                .filter(|w| w.ledger.verify_invariants().is_ok());
            let mut world = match live_candidate {
                Some(w) => w,
                None => match store.load_latest_snapshot(&meta.room_id) {
                    Ok(Some(w)) => {
                        if let Err(err) = w.ledger.verify_invariants() {
                            eprintln!(
                                "[room:{}] 跳过损坏快照的启动恢复: {err}",
                                meta.room_id
                            );
                            continue;
                        }
                        w
                    }
                    _ => continue,
                },
            };
            // Never run an archived room under a different epoch or different AI weights.
            let (room_data, room_luts) = if !world.bundle_hash.is_empty()
                && world.bundle_hash != active_data.bundle_hash
            {
                let archived = store.load_bundle_blob(&world.bundle_hash).ok().flatten()
                    .and_then(|blob| CompiledV2Data::from_archive_blob(&blob).ok())
                    .filter(|data| data.bundle_hash == world.bundle_hash)
                    .and_then(|data| V2LuaRuntime::dry_run_validate(data.clone()).ok().map(|luts| (data, luts)));
                let Some(bundle) = archived else {
                    eprintln!("[room-mgr] cannot restore {} without validated bundle {}", meta.room_id, world.bundle_hash);
                    continue;
                };
                bundle
            } else {
                (active_data.clone(), active_luts.clone())
            };
            let ai_weights = V2AiWeights::from_data(&room_data.ai_weights);
            max_restored_rev = max_restored_rev.max(world.rules_cfg.lua_revision);
            world.bind_runtime(room_data, room_luts);
            sc_core::v2::wild_factions::ensure_alien_ship_deck_states_migrated(&mut world);
            let Ok(mut room_store) = open_store(&self.db_path) else {
                continue;
            };
            let lord_token = if meta.lord_token.is_empty() {
                format!("lord_{}", generate_secret_hex(16))
            } else {
                meta.lord_token.clone()
            };
            let corp_token = if meta.corp_token.is_empty() {
                format!("corp_{}", generate_secret_hex(16))
            } else {
                meta.corp_token.clone()
            };
            let clock_mode = parse_clock_mode(&meta.clock_mode);
            if meta.lord_token.is_empty() || meta.corp_token.is_empty() {
                let _ = room_store.save_room_auth(
                    &meta.room_id,
                    &lord_token,
                    &corp_token,
                    clock_mode_to_str(clock_mode),
                );
            }
            if let Ok(handle) = self.spawn_room_actor(
                meta.room_id.clone(),
                meta.name.clone(),
                world,
                room_store,
                ai_weights.clone(),
                clock_mode,
                lord_token,
                corp_token,
            ) {
                if let Ok(mut rooms) = self.rooms.write() {
                    rooms.insert(meta.room_id, handle);
                }
            }
        }
        if max_restored_rev > 0 {
            if let Ok(mut cache) = self.rules_cache.write() {
                if max_restored_rev > cache.revision {
                    cache.revision = max_restored_rev;
                    cache.rules.lua_revision = max_restored_rev;
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_room_actor(
        &self,
        room_id: String,
        room_name: String,
        world: WorldV2,
        store: V2Store,
        ai_weights: V2AiWeights,
        clock_mode: ClockMode,
        lord_token: String,
        corp_token: String,
    ) -> Result<RoomHandle, String> {
        let map_seed = world.map_seed.clone();
        let lord_polity_id = world.player_polity_id.clone();
        let corp_id = world.player_corp_id.clone();
        let lord_seat = Seat::Lord {
            polity_id: lord_polity_id.clone(),
        };
        let corp_seat = Seat::Corp {
            corp_id: corp_id.clone(),
        };

        let (init_lord_view, init_corp_view) = project_both_seats(&world, &lord_seat, &corp_seat);
        let (lord_val, lord_hash) = serialize_view_and_hash(&init_lord_view);
        let (corp_val, corp_hash) = serialize_view_and_hash(&init_corp_view);

        let clock_ctrl = ClockController::new(clock_mode);
        let init_clock = clock_ctrl.snapshot(
            is_lord_ai(&world),
            is_corp_ai(&world),
            None,
            world.game_over_reason.is_some(),
        );

        let shared = Arc::new(RwLock::new(RoomSharedSnapshot {
            preview_bundle: (world.data_arc(), world.runtime_luts.clone().expect("bound preview")),
            lua_revision: world.rules_cfg.lua_revision,
            day: world.clock.day,
            date: world.clock.format_date(),
            month_index: world.clock.month_index(),
            lord_rev: 1,
            corp_rev: 1,
            lord_view: lord_val,
            lord_hash,
            corp_view: corp_val,
            corp_hash,
            corp_state_for_preview: world.corps.get(&world.player_corp_id).cloned(),
            clock: init_clock,
            game_over_reason: world.game_over_reason.clone(),
        }));

        let (tx, rx) = mpsc::unbounded_channel();
        let actor = RoomActor::new(
            room_id.clone(),
            room_name.clone(),
            self.scripts_dir.clone(),
            world,
            store,
            ai_weights,
            clock_ctrl,
            lord_seat,
            corp_seat,
            init_lord_view,
            init_corp_view,
            Arc::clone(&shared),
        );

        let thread_name = format!("sc-room-{room_id}");
        std::thread::Builder::new()
            .name(thread_name)
            .spawn(move || {
                match tokio::runtime::Builder::new_current_thread()
                    .enable_time()
                    .build()
                {
                    Ok(rt) => rt.block_on(actor.run(rx)),
                    Err(err) => {
                        eprintln!("[room:{}] 无法启动房间局部事件循环: {err}", actor.room_id);
                    }
                }
            })
            .map_err(|e| format!("无法启动房间 OS 线程: {e}"))?;

        Ok(RoomHandle {
            room_id,
            name: room_name,
            map_seed,
            lord_polity_id,
            corp_id,
            clock_mode,
            lord_token,
            corp_token,
            tx,
            shared,
        })
    }

    pub fn lua_revision(&self) -> u64 {
        self.rules_cache
            .read()
            .map(|c| c.revision)
            .unwrap_or(1)
    }

    pub fn room_exists(&self, room_id: &str) -> bool {
        self.rooms
            .read()
            .map(|m| m.contains_key(room_id))
            .unwrap_or(false)
    }

    pub fn get_room_handle(&self, room_id: &str) -> Option<RoomHandle> {
        self.rooms.read().ok()?.get(room_id).cloned()
    }

    /// Resolve a first-frame `Hello { token }` strictly to `(seat, session_id)`.
    pub fn resolve_token(&self, room_id: &str, token: &str) -> Option<AuthResolution> {
        let handle = self.get_room_handle(room_id)?;
        let (seat, partner_seat) = if constant_time_eq(token, &handle.lord_token) {
            (handle.lord_seat(), handle.corp_seat())
        } else if constant_time_eq(token, &handle.corp_token) {
            (handle.corp_seat(), handle.lord_seat())
        } else {
            return None;
        };
        let session_id = format!("sess_{}", generate_secret_hex(12));
        Some(AuthResolution {
            room_id: handle.room_id.clone(),
            seat,
            partner_seat,
            session_id,
            handle,
        })
    }

    pub fn create_room(&self, req: CreateRoomReq) -> Result<CreateRoomResp, String> {
        let room_name = if req.name.trim().is_empty() {
            default_room_name()
        } else {
            req.name.trim().to_string()
        };
        let map_seed = req
            .map_seed
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("sc_{}", generate_secret_hex(6)));
        let system_count = if req.system_count == 0 {
            default_system_count()
        } else {
            req.system_count
        };
        let empire_count = if req.empire_count == 0 {
            default_empire_count()
        } else {
            req.empire_count
        };
        let lord_name = if req.lord_name.trim().is_empty() {
            default_lord_name()
        } else {
            req.lord_name.trim().to_string()
        };
        let corp_name = if req.corp_name.trim().is_empty() {
            default_corp_name()
        } else {
            req.corp_name.trim().to_string()
        };

        let room_id = format!("room_{}", generate_secret_hex(6));
        let lord_token = format!("lord_{}", generate_secret_hex(16));
        let corp_token = format!("corp_{}", generate_secret_hex(16));

        let (rules_cfg, ai_weights, active_data, active_luts) = {
            let guard = self
                .rules_cache
                .read()
                .map_err(|_| "规则缓存锁已损坏".to_string())?;
            (
                guard.rules.clone(),
                guard.weights.clone(),
                guard.data.clone(),
                guard.luts.clone(),
            )
        };

        let spec = GalaxySpec {
            map_seed: map_seed.clone(),
            system_count,
            empire_count,
            use_static_test_map: req.use_static_test_map,
        };

        let lord_is_ai = if req.lord_tutorial { false } else { req.lord_is_ai };
        let corp_is_ai = if req.lord_tutorial { true } else { req.corp_is_ai };
        let mut world = new_world_v2_with_bundle(
            room_id.clone(),
            &spec,
            lord_name,
            corp_name,
            lord_is_ai,
            corp_is_ai,
            rules_cfg,
            active_data.clone(),
            active_luts,
        )
        .map_err(|e| format!("初始化 V2 世界失败: {e}"))?;

        if req.lord_tutorial {
            enable_lord_tutorial(&mut world);
        }

        world
            .ledger
            .verify_invariants()
            .map_err(|e| format!("初始账本守恒校验失败: {e}"))?;

        let mut store = open_store(&self.db_path)?;
        store
            .save_snapshot_atomic(&world, &room_name)
            .map_err(|e| format!("持久化初始快照失败: {e}"))?;
        store
            .save_live_state_with_bundle_atomic(&world, &room_name, &active_data)
            .map_err(|e| format!("持久化初始实时状态失败: {e}"))?;
        store
            .save_room_auth(
                &room_id,
                &lord_token,
                &corp_token,
                clock_mode_to_str(req.clock_mode),
            )
            .map_err(|e| format!("持久化房间令牌失败: {e}"))?;

        let lord_polity_id = world.player_polity_id.clone();
        let corp_id = world.player_corp_id.clone();
        let handle = self.spawn_room_actor(
            room_id.clone(),
            room_name.clone(),
            world,
            store,
            ai_weights,
            req.clock_mode,
            lord_token.clone(),
            corp_token.clone(),
        )?;

        {
            let mut rooms = self
                .rooms
                .write()
                .map_err(|_| "房间注册表写锁已损坏".to_string())?;
            rooms.insert(room_id.clone(), handle);
        }

        Ok(CreateRoomResp {
            ws_url: format!("/ws/rooms/{room_id}"),
            room_id,
            name: room_name,
            map_seed,
            lord_polity_id,
            corp_id,
            lord_token,
            corp_token,
            clock_mode: req.clock_mode,
        })
    }

    pub fn join_room(&self, req: JoinRoomReq) -> Result<JoinRoomResp, String> {
        self.join_room_with_origin(req, false)
    }

    pub fn join_room_with_origin(
        &self,
        req: JoinRoomReq,
        is_loopback: bool,
    ) -> Result<JoinRoomResp, String> {
        let role = req.role.trim().to_ascii_lowercase();
        if role != "lord" && role != "corp" {
            return Err("席位角色必须为 \"lord\" 或 \"corp\"".to_string());
        }

        let handle = self
            .get_room_handle(&req.room_id)
            .ok_or_else(|| format!("找不到房间: {}", req.room_id))?;

        let (seat, expected_token, connected, is_ai) = {
            let snap = handle
                .shared
                .read()
                .map_err(|_| "房间状态快照锁已损坏".to_string())?;
            if role == "lord" {
                (
                    handle.lord_seat(),
                    handle.lord_token.clone(),
                    snap.clock.lord_connected,
                    snap.clock.lord_is_ai,
                )
            } else {
                (
                    handle.corp_seat(),
                    handle.corp_token.clone(),
                    snap.clock.corp_connected,
                    snap.clock.corp_is_ai,
                )
            }
        };

        if connected {
            let valid_reclaim = req
                .token
                .as_deref()
                .is_some_and(|t| constant_time_eq(t, &expected_token));
            let local_copilot_ok = req.copilot && is_loopback;
            if !valid_reclaim && !local_copilot_ok {
                return Err(format!(
                    "席位 {role} 已有真人玩家在线；如需重连请携带原席位令牌（本机 CLI 协同请使用 copilot/attach）"
                ));
            }
        }

        // If seat is currently AI-controlled, switch it to Human via logged `Seat::System` command.
        if is_ai {
            let joiner = req
                .player_name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("human_player");
            handle.send(RoomMsg::SwitchController {
                seat: seat.clone(),
                controller: ControllerKind::Human { session_id: None },
                reason: format!("join_room:{joiner}"),
            })?;
        }

        Ok(JoinRoomResp {
            ws_url: format!("/ws/rooms/{}", handle.room_id),
            room_id: handle.room_id.clone(),
            role,
            seat,
            token: expected_token,
            clock_mode: handle.clock_mode,
        })
    }

    /// Execute a `SeatCommand` synchronously via the exact same authoritative `RoomActor` path
    /// as WebSocket UI frames, immediately broadcasting live `Patch` updates to all connected browsers.
    pub async fn submit_cmd_sync(&self, req: RoomCmdReq) -> Result<SyncCmdResp, String> {
        static CLI_NONCE: AtomicU64 = AtomicU64::new(9_000_000_000_000);
        let auth = self
            .resolve_token(&req.room_id, &req.token)
            .ok_or_else(|| "无效的房间或席位访问令牌".to_string())?;
        let nonce = req
            .nonce
            .unwrap_or_else(|| CLI_NONCE.fetch_add(1, Ordering::Relaxed));
        let (tx, rx) = oneshot::channel();
        auth.handle.send(RoomMsg::SubmitCmdSync {
            seat: auth.seat,
            nonce,
            target_day: req.target_day,
            cmd: req.cmd,
            reply: tx,
        })?;
        rx.await
            .map_err(|_| "房间线程在返回命令回执前关闭".to_string())
    }

    pub async fn explain(&self, room: &str, token: &str, kind: String, id: String) -> Option<ViewExplainResponse> {
        let auth = self.resolve_token(room, token)?;
        let (reply, rx) = oneshot::channel();
        auth.handle.send(RoomMsg::Explain { seat: auth.seat, kind, id, reply }).ok()?;
        rx.await.ok()?
    }

    /// Advance 1..360 simulation days synchronously via `RoomActor`, broadcasting live updates to all browsers.
    pub async fn step_days_sync(&self, req: RoomStepReq) -> Result<SyncStepResp, String> {
        let auth = self
            .resolve_token(&req.room_id, &req.token)
            .ok_or_else(|| "无效的房间或席位访问令牌".to_string())?;
        let (tx, rx) = oneshot::channel();
        auth.handle.send(RoomMsg::StepDaysSync {
            seat: auth.seat,
            days: req.days,
            pause_first: req.pause_first,
            reply: tx,
        })?;
        rx.await
            .map_err(|_| "房间线程在推进推演前关闭".to_string())?
    }

    /// Update pause/speed vote synchronously via `RoomActor` and broadcast `ClockState` to all browsers.
    pub async fn clock_vote_sync(&self, req: RoomClockReq) -> Result<ClockStatePayload, String> {
        let auth = self
            .resolve_token(&req.room_id, &req.token)
            .ok_or_else(|| "无效的房间或席位访问令牌".to_string())?;
        let (tx, rx) = oneshot::channel();
        auth.handle.send(RoomMsg::ClockVoteSync {
            seat: auth.seat,
            paused: req.paused,
            speed: req.speed,
            reply: tx,
        })?;
        rx.await
            .map_err(|_| "房间线程在更新时钟前关闭".to_string())
    }

    /// Toggle AI takeover on own or partner seat synchronously and broadcast updates to all browsers.
    pub async fn toggle_ai_sync(&self, req: RoomToggleAiReq) -> Result<ClockStatePayload, String> {
        let auth = self
            .resolve_token(&req.room_id, &req.token)
            .ok_or_else(|| "无效的房间或席位访问令牌".to_string())?;
        let is_partner = req
            .target
            .as_deref()
            .is_some_and(|t| t.eq_ignore_ascii_case("partner"));
        let target_seat = if is_partner {
            auth.partner_seat
        } else {
            auth.seat
        };
        let (tx, rx) = oneshot::channel();
        auth.handle.send(RoomMsg::ToggleAiSync {
            target_seat,
            enabled: req.enabled,
            reason: if is_partner {
                "cli_toggle_partner_ai".to_string()
            } else {
                "cli_toggle_ai".to_string()
            },
            reply: tx,
        })?;
        rx.await
            .map_err(|_| "房间线程在切换 AI 托管前关闭".to_string())
    }

    pub fn list_rooms(&self) -> Vec<RoomListItem> {
        let Ok(guard) = self.rooms.read() else {
            return Vec::new();
        };
        let mut items = Vec::with_capacity(guard.len());
        for handle in guard.values() {
            if let Ok(snap) = handle.shared.read() {
                items.push(RoomListItem {
                    room_id: handle.room_id.clone(),
                    name: handle.name.clone(),
                    map_seed: handle.map_seed.clone(),
                    day: snap.day,
                    date: snap.date.clone(),
                    month_index: snap.month_index,
                    clock_mode: handle.clock_mode,
                    paused: snap.clock.paused,
                    effective_speed: snap.clock.effective_speed,
                    lord_connected: snap.clock.lord_connected,
                    corp_connected: snap.clock.corp_connected,
                    lord_is_ai: snap.clock.lord_is_ai,
                    corp_is_ai: snap.clock.corp_is_ai,
                    frozen_fault: snap.clock.frozen_fault.clone(),
                    game_over_reason: snap.game_over_reason.clone(),
                });
            }
        }
        items.sort_by(|a, b| a.room_id.cmp(&b.room_id));
        items
    }

    pub fn current_data(&self) -> Arc<CompiledV2Data> {
        self.rules_cache.read().unwrap_or_else(|err| err.into_inner()).data.clone()
    }

    /// Hot-reload Layer-1 JSON (`data/v2/`) + Layer-2 Lua (`scripts/v2/`), enforcing:
    /// 1. Strict `dense_id_tables` equality (refuses silent entity ID shifts live),
    /// 2. Bytecode gate + batch LUT baking + 0-Tick smoke test on a throwaway validation VM,
    /// 3. Atomic push to all active rooms (never mutating active warships or `cosmos_genesis_id`).
    pub fn reload_lua_all(&self) -> Result<u64, String> {
        let _reload_guard = self
            .reload_lock
            .lock()
            .map_err(|_| "热重载互斥锁已损坏".to_string())?;

        let (staged_data, staged_luts, mut rules, weights) =
            sc_script::v2::load_v2_compiled_bundle(&self.scripts_dir)
                .map_err(|e| e.to_string())?;

        // Pre-validate resident PolicyHost construction BEFORE committing cache or notifying rooms!
        V2LuaPolicyHost::from_compiled_with_luts(staged_data.clone(), staged_luts.clone())
            .map_err(|e| format!("热重载宿主预校验失败: {e}"))?;

        let prev_cache = {
            let cache = self
                .rules_cache
                .read()
                .map_err(|_| "规则缓存读锁已损坏".to_string())?;
            cache
                .data
                .check_hot_reload_compatible(&staged_data)
                .map_err(|e| e.to_string())?;
            cache.clone()
        };

        let room_handles: Vec<(String, RoomHandle)> = {
            let rooms_guard = self
                .rooms
                .read()
                .map_err(|_| "房间表读锁已损坏".to_string())?;
            rooms_guard
                .iter()
                .map(|(rid, h)| (rid.clone(), h.clone()))
                .collect()
        };

        let max_room_rev = room_handles
            .iter()
            .filter_map(|(_, h)| h.shared.read().ok().map(|s| s.lua_revision))
            .max()
            .unwrap_or(0);
        let next_rev = prev_cache.revision.max(max_room_rev) + 1;
        rules.lua_revision = next_rev;

        let mut dispatched: Vec<(
            String,
            std::sync::mpsc::SyncSender<bool>,
            std::sync::mpsc::Receiver<Result<(), String>>,
            std::sync::mpsc::Receiver<Result<bool, String>>,
        )> = Vec::with_capacity(room_handles.len());
        let mut prep_err: Option<String> = None;

        for (rid, handle) in &room_handles {
            let (prep_tx, prep_rx) = std::sync::mpsc::sync_channel(1);
            let (dec_tx, dec_rx) = std::sync::mpsc::sync_channel(1);
            let (done_tx, done_rx) = std::sync::mpsc::sync_channel(1);
            match handle.send(RoomMsg::UpdateRules {
                rules: rules.clone(),
                weights: weights.clone(),
                data: staged_data.clone(),
                luts: staged_luts.clone(),
                prep_reply: prep_tx,
                decision_rx: dec_rx,
                done_reply: done_tx,
            }) {
                Ok(()) => dispatched.push((rid.clone(), dec_tx, prep_rx, done_rx)),
                Err(e) => {
                    prep_err = Some(format!("房间 {rid} 投递热重载消息失败: {e}"));
                    break;
                }
            }
        }

        // Barrier Phase 1: ONE shared batch deadline across ALL dispatched rooms (no per-room cumulative drift!).
        let prep_deadline = Instant::now() + std::time::Duration::from_secs(15);
        let mut prepared: Vec<(
            String,
            std::sync::mpsc::SyncSender<bool>,
            std::sync::mpsc::Receiver<Result<bool, String>>,
        )> = Vec::with_capacity(dispatched.len());
        for (rid, dec_tx, prep_rx, done_rx) in dispatched {
            let rem = prep_deadline.saturating_duration_since(Instant::now());
            match prep_rx.recv_timeout(rem) {
                Ok(Ok(())) => prepared.push((rid, dec_tx, done_rx)),
                Ok(Err(err)) => {
                    if prep_err.is_none() {
                        prep_err = Some(format!("房间 {rid} 准备或持久化热重载失败: {err}"));
                    }
                    drop(dec_tx);
                }
                Err(err) => {
                    if prep_err.is_none() {
                        prep_err = Some(format!("房间 {rid} 准备热重载超时或断开: {err}"));
                    }
                    // Signal abort and drop sender so any late Phase-1 completion immediately unblocks
                    // `decision_rx.recv()` and purges its tentative SQLite epoch before ever resuming!
                    let _ = dec_tx.send(false);
                    drop(dec_tx);
                }
            }
        }

        // Barrier Phase 2: Atomic Commit (only if ALL rooms prepared) or Synchronous Abort & Purge!
        if let Some(mut err) = prep_err {
            let mut abort_waiters = Vec::with_capacity(prepared.len());
            for (rid, dec_tx, done_rx) in prepared {
                let _ = dec_tx.send(false);
                drop(dec_tx);
                abort_waiters.push((rid, done_rx));
            }
            let mut rb_failures: Vec<String> = Vec::new();
            for (rid, done_rx) in abort_waiters {
                match done_rx.recv_timeout(std::time::Duration::from_secs(10)) {
                    Ok(Ok(false)) => {}
                    Ok(Ok(true)) => rb_failures.push(format!("{rid}: 收到中止指令但异常返回已提交")),
                    Ok(Err(rb_e)) => rb_failures.push(format!("{rid}: {rb_e}")),
                    Err(rb_e) => rb_failures.push(format!("{rid}: 中止回滚确认超时 ({rb_e})")),
                }
            }
            if !rb_failures.is_empty() {
                err.push_str(&format!("；兄弟房间中止清理异常：[{}]", rb_failures.join(", ")));
            }
            return Err(err);
        }

        let commit_deadline = Instant::now() + std::time::Duration::from_secs(10);
        let mut commit_waiters = Vec::with_capacity(prepared.len());
        let mut commit_failures: Vec<String> = Vec::new();
        for (rid, dec_tx, done_rx) in prepared {
            if dec_tx.send(true).is_err() {
                commit_failures.push(format!("{rid}: 二阶段提交指令投递失败（房间线程已断开）"));
            } else {
                drop(dec_tx);
                commit_waiters.push((rid, done_rx));
            }
        }
        for (rid, done_rx) in commit_waiters {
            let rem = commit_deadline.saturating_duration_since(Instant::now());
            match done_rx.recv_timeout(rem) {
                Ok(Ok(true)) => {}
                Ok(Ok(false)) => commit_failures.push(format!("{rid}: 二阶段提交被房间判定为中止回滚")),
                Ok(Err(ce)) => commit_failures.push(format!("{rid}: {ce}")),
                Err(ce) => commit_failures.push(format!("{rid}: 提交发布超时 ({ce})")),
            }
        }
        if !commit_failures.is_empty() {
            return Err(format!(
                "热重载二阶段发布异常：[{}]",
                commit_failures.join(", ")
            ));
        }

        {
            let mut cache = self
                .rules_cache
                .write()
                .map_err(|_| "规则缓存写锁已损坏".to_string())?;
            cache.revision = next_rev;
            cache.rules = rules;
            cache.weights = weights;
            cache.data = staged_data;
            cache.luts = staged_luts;
        }
        Ok(next_rev)
    }

    /// HTTP fallback / health inspection: strictly scoped to the seat matching `token`.
    pub fn get_seat_snapshot(&self, room_id: &str, token: &str) -> Result<Value, String> {
        let handle = self
            .get_room_handle(room_id)
            .ok_or_else(|| format!("找不到房间: {room_id}"))?;
        let snap = handle
            .shared
            .read()
            .map_err(|_| "房间状态快照锁已损坏".to_string())?;

        if constant_time_eq(token, &handle.lord_token) {
            Ok(json!({
                "room_id": handle.room_id,
                "rev": snap.lord_rev,
                "lua_revision": snap.lua_revision,
                "day": snap.day,
                "date": snap.date,
                "month_index": snap.month_index,
                "seat": handle.lord_seat(),
                "clock": snap.clock,
                "view": snap.lord_view,
                "view_hash": snap.lord_hash,
            }))
        } else if constant_time_eq(token, &handle.corp_token) {
            Ok(json!({
                "room_id": handle.room_id,
                "rev": snap.corp_rev,
                "lua_revision": snap.lua_revision,
                "day": snap.day,
                "date": snap.date,
                "month_index": snap.month_index,
                "seat": handle.corp_seat(),
                "clock": snap.clock,
                "view": snap.corp_view,
                "view_hash": snap.corp_hash,
            }))
        } else {
            Err("无效的席位访问令牌".to_string())
        }
    }

    /// Read-only access to the authenticated Corporation's live engineering state for CAD preview endpoints
    /// (ONLY returns `Some(CorpState)` when `token` matches `corp_token`; callers strictly run `use_true = false`!).
    pub fn preview_context(
        &self,
        room_id: Option<&str>,
        token: Option<&str>,
    ) -> (PreviewBundle, Option<sc_core::v2::types::CorpState>) {
        if let (Some(handle), Some(token)) = (room_id.and_then(|id| self.get_room_handle(id)), token) {
            if constant_time_eq(token, &handle.corp_token) {
                let snap = handle.shared.read().unwrap_or_else(|err| err.into_inner());
                return (snap.preview_bundle.clone(), snap.corp_state_for_preview.clone());
            }
        }
        let cache = self.rules_cache.read().unwrap_or_else(|err| err.into_inner());
        ((cache.data.clone(), cache.luts.clone()), None)
    }

    /// Authoritative Pure-Rust Live JIT Ship Build Quote computed directly inside `RoomActor`
    /// (authenticated strictly to `corp_token`, zero stale-state drift, returns binding `quote_hash`).
    pub async fn quote_ship_build_jit(
        &self,
        room_id: &str,
        token: &str,
        blueprint_id: String,
        contract_id: Option<String>,
        deployment_mode: Option<String>,
        channel: sc_core::v2::types::JitProcurementChannel,
    ) -> Result<sc_core::v2::types::ShipBuildQuoteV2, String> {
        let handle = self
            .get_room_handle(room_id)
            .ok_or_else(|| format!("找不到房间: {room_id}"))?;
        if !constant_time_eq(token, &handle.corp_token) {
            return Err("仅限已鉴权的公司席位令牌查询造船实时核价单".to_string());
        }
        let corp_id = handle.corp_id.clone();
        let (tx, rx) = oneshot::channel();
        handle.send(RoomMsg::QuoteShipBuild {
            corp_id,
            blueprint_id,
            contract_id,
            deployment_mode,
            channel,
            reply: tx,
        })?;
        rx.await
            .map_err(|_| "房间协程未响应实时核价请求".to_string())
    }

    /// Authoritative Pure-Rust Live In-Port Interior FitOut Refit Preview computed inside `RoomActor`
    /// (authenticated to EITHER `lord_token` or `corp_token`, zero JS math!).
    pub async fn preview_ship_interior_refit(
        &self,
        room_id: &str,
        token: &str,
        ship_id: String,
        cell_fitouts: Option<std::collections::BTreeMap<u8, sc_core::v2::ship_blocks::FitOutKind>>,
        preset_id: Option<String>,
    ) -> Result<sc_core::v2::ship_blocks::ShipInteriorRefitPreviewResponse, String> {
        let auth = self
            .resolve_token(room_id, token)
            .ok_or_else(|| "无效的房间或席位访问令牌".to_string())?;
        let (tx, rx) = oneshot::channel();
        auth.handle.send(RoomMsg::PreviewShipInteriorRefit {
            seat: auth.seat,
            ship_id,
            cell_fitouts,
            preset_id,
            reply: tx,
        })?;
        rx.await
            .map_err(|_| "房间协程未响应内饰改装预演请求".to_string())
    }

    /// Authoritative Pure-Rust `vtruth`-isolated Social Academy & Council Preview
    /// (`POST /api/v2/society.preview`, strictly read-only, Lord seat only!).
    pub async fn preview_society(
        &self,
        room_id: &str,
        token: &str,
        cmd: SeatCommand,
        horizon_months: u16,
    ) -> Result<sc_core::v2::society::SocietyPreview, String> {
        let auth = self
            .resolve_token(room_id, token)
            .ok_or_else(|| "无效的房间或席位访问令牌".to_string())?;
        let (tx, rx) = oneshot::channel();
        auth.handle.send(RoomMsg::PreviewSociety {
            seat: auth.seat,
            cmd,
            horizon_months,
            reply: tx,
        })?;
        rx.await
            .map_err(|_| "房间协程未响应社会预演请求".to_string())?
    }

    /// Authoritative Pure-Rust/Lua Live 6-Slot Wargear Loadout Preview (`POST /api/v2/wargear.preview`, zero JS math!).
    pub async fn preview_wargear_loadout(
        &self,
        room_id: &str,
        token: &str,
        warrior_id: String,
        slot_items: std::collections::BTreeMap<String, Option<String>>,
    ) -> Result<sc_core::v2::vanguard::WargearPreviewResponse, String> {
        let auth = self
            .resolve_token(room_id, token)
            .ok_or_else(|| "无效的房间或席位访问令牌".to_string())?;
        let (tx, rx) = oneshot::channel();
        auth.handle.send(RoomMsg::PreviewWargearLoadout {
            seat: auth.seat,
            warrior_id,
            slot_items,
            reply: tx,
        })?;
        rx.await
            .map_err(|_| "房间协程未响应单兵战甲预演请求".to_string())
    }

    /// Trigger manual rollback to last verified monthly snapshot (e.g. after fault freeze).
    pub fn rollback_room(&self, room_id: &str, token: &str) -> Result<String, String> {
        let auth = self
            .resolve_token(room_id, token)
            .ok_or_else(|| "无效的房间或席位令牌".to_string())?;
        auth.handle.send(RoomMsg::RollbackLastVerified {
            reason: format!("manual_rollback_by_{:?}", auth.seat),
        })?;
        Ok("已请求回滚至最近已验证快照".to_string())
    }
}

impl Drop for RoomManager {
    fn drop(&mut self) {
        if let Ok(rooms) = self.rooms.read() {
            for handle in rooms.values() {
                let _ = handle.send(RoomMsg::Shutdown);
            }
        }
    }
}

// ============================= Clock Negotiation Controller =============================

struct ClockController {
    mode: ClockMode,
    lord_want_paused: bool,
    lord_want_speed: u8,
    corp_want_paused: bool,
    corp_want_speed: u8,
    lord_ever_connected: bool,
    corp_ever_connected: bool,
    lord_connected: bool,
    corp_connected: bool,
    lord_pause_lease_ms: u64,
    corp_pause_lease_ms: u64,
    lord_disconnect_grace_ms: u64,
    corp_disconnect_grace_ms: u64,
    auto_paused_by_disconnect: bool,
    last_accounting: Instant,
    next_day_tick: Option<Instant>,
    last_keyframe_slowdown_day: u64,
}

struct TimedLeaseActions {
    takeover_seats: Vec<Seat>,
    notices: Vec<String>,
    clock_changed: bool,
}

impl ClockController {
    fn new(mode: ClockMode) -> Self {
        Self {
            mode,
            lord_want_paused: true,
            lord_want_speed: 1,
            corp_want_paused: true,
            corp_want_speed: 1,
            lord_ever_connected: false,
            corp_ever_connected: false,
            lord_connected: false,
            corp_connected: false,
            lord_pause_lease_ms: TIMED_LEASE_PAUSE_MS,
            corp_pause_lease_ms: TIMED_LEASE_PAUSE_MS,
            lord_disconnect_grace_ms: TIMED_LEASE_DISCONNECT_MS,
            corp_disconnect_grace_ms: TIMED_LEASE_DISCONNECT_MS,
            auto_paused_by_disconnect: false,
            last_accounting: Instant::now(),
            next_day_tick: None,
            last_keyframe_slowdown_day: 0,
        }
    }

    fn effective(&self, lord_is_ai: bool, corp_is_ai: bool, frozen: bool, game_over: bool) -> (bool, u8) {
        if frozen || game_over {
            return (true, MIN_SPEED);
        }
        // Auto-freeze when both human seats are offline.
        if !self.lord_connected && !self.corp_connected {
            return (true, MIN_SPEED);
        }

        let lord_speed = self.lord_want_speed.clamp(MIN_SPEED, MAX_SPEED);
        let corp_speed = self.corp_want_speed.clamp(MIN_SPEED, MAX_SPEED);

        match (self.lord_connected, self.corp_connected) {
            (true, true) => match (lord_is_ai, corp_is_ai) {
                (false, false) | (true, true) => (
                    self.lord_want_paused || self.corp_want_paused || self.auto_paused_by_disconnect,
                    lord_speed.min(corp_speed),
                ),
                (false, true) => (self.lord_want_paused, lord_speed),
                (true, false) => (self.corp_want_paused, corp_speed),
            },
            (true, false) => {
                if corp_is_ai || !self.corp_ever_connected {
                    (self.lord_want_paused, lord_speed)
                } else {
                    (
                        self.lord_want_paused || self.auto_paused_by_disconnect,
                        lord_speed,
                    )
                }
            }
            (false, true) => {
                if lord_is_ai || !self.lord_ever_connected {
                    (self.corp_want_paused, corp_speed)
                } else {
                    (
                        self.corp_want_paused || self.auto_paused_by_disconnect,
                        corp_speed,
                    )
                }
            }
            (false, false) => (true, MIN_SPEED),
        }
    }

    fn lord_disconnect_active(&self, lord_is_ai: bool) -> bool {
        self.mode == ClockMode::TimedLease
            && !self.lord_connected
            && self.lord_ever_connected
            && !lord_is_ai
            && self.corp_connected
    }

    fn corp_disconnect_active(&self, corp_is_ai: bool) -> bool {
        self.mode == ClockMode::TimedLease
            && !self.corp_connected
            && self.corp_ever_connected
            && !corp_is_ai
            && self.lord_connected
    }

    fn snapshot(
        &self,
        lord_is_ai: bool,
        corp_is_ai: bool,
        frozen_fault: Option<String>,
        game_over: bool,
    ) -> ClockStatePayload {
        let (paused, effective_speed) =
            self.effective(lord_is_ai, corp_is_ai, frozen_fault.is_some(), game_over);
        ClockStatePayload {
            mode: self.mode,
            paused,
            effective_speed,
            lord_want_paused: self.lord_want_paused,
            lord_want_speed: self.lord_want_speed,
            corp_want_paused: self.corp_want_paused,
            corp_want_speed: self.corp_want_speed,
            lord_connected: self.lord_connected,
            corp_connected: self.corp_connected,
            lord_is_ai,
            corp_is_ai,
            lord_pause_lease_secs: self.lord_pause_lease_ms.div_ceil(1_000) as u32,
            corp_pause_lease_secs: self.corp_pause_lease_ms.div_ceil(1_000) as u32,
            lord_disconnect_secs_left: if self.lord_disconnect_active(lord_is_ai) {
                Some(self.lord_disconnect_grace_ms.div_ceil(1_000) as u32)
            } else {
                None
            },
            corp_disconnect_secs_left: if self.corp_disconnect_active(corp_is_ai) {
                Some(self.corp_disconnect_grace_ms.div_ceil(1_000) as u32)
            } else {
                None
            },
            frozen_fault,
        }
    }

    fn on_seat_connected(&mut self, is_lord: bool) {
        let was_first_time = if is_lord {
            !self.lord_ever_connected
        } else {
            !self.corp_ever_connected
        };
        if is_lord {
            self.lord_connected = true;
            self.lord_ever_connected = true;
            if was_first_time && self.corp_connected && !self.corp_want_paused {
                self.lord_want_paused = false;
                self.lord_want_speed = self.corp_want_speed;
            }
        } else {
            self.corp_connected = true;
            self.corp_ever_connected = true;
            if was_first_time && self.lord_connected && !self.lord_want_paused {
                self.corp_want_paused = false;
                self.corp_want_speed = self.lord_want_speed;
            }
        }
        if self.lord_connected && self.corp_connected {
            self.auto_paused_by_disconnect = false;
        }
    }

    fn on_seat_disconnected(&mut self, is_lord: bool, seat_is_ai: bool) {
        if is_lord {
            self.lord_connected = false;
        } else {
            self.corp_connected = false;
        }
        let other_connected = if is_lord {
            self.corp_connected
        } else {
            self.lord_connected
        };
        if !seat_is_ai && other_connected {
            self.auto_paused_by_disconnect = true;
        }
    }

    fn set_vote(&mut self, is_lord: bool, paused: bool, speed: u8) {
        let clamped = speed.clamp(MIN_SPEED, MAX_SPEED);
        if is_lord {
            if self.mode == ClockMode::TimedLease && paused && self.lord_pause_lease_ms == 0 {
                // Pause lease depleted; only accept speed update.
                self.lord_want_speed = clamped;
            } else {
                self.lord_want_paused = paused;
                self.lord_want_speed = clamped;
            }
            if !paused && self.mode == ClockMode::CoopFlexible {
                self.auto_paused_by_disconnect = false;
            }
        } else {
            if self.mode == ClockMode::TimedLease && paused && self.corp_pause_lease_ms == 0 {
                self.corp_want_speed = clamped;
            } else {
                self.corp_want_paused = paused;
                self.corp_want_speed = clamped;
            }
            if !paused && self.mode == ClockMode::CoopFlexible {
                self.auto_paused_by_disconnect = false;
            }
        }
    }

    fn sync_tick_schedule(
        &mut self,
        now: Instant,
        lord_is_ai: bool,
        corp_is_ai: bool,
        frozen: bool,
        game_over: bool,
    ) {
        let (paused, speed) = self.effective(lord_is_ai, corp_is_ai, frozen, game_over);
        if paused {
            self.next_day_tick = None;
        } else {
            let desired = now + speed_interval(speed);
            if self.next_day_tick.map_or(true, |cur| cur > desired) {
                self.next_day_tick = Some(desired);
            }
        }
    }

    fn drop_speed_to_baseline(&mut self) -> bool {
        let mut changed = false;
        if self.lord_want_speed > MIN_SPEED {
            self.lord_want_speed = MIN_SPEED;
            changed = true;
        }
        if self.corp_want_speed > MIN_SPEED {
            self.corp_want_speed = MIN_SPEED;
            changed = true;
        }
        changed
    }

    fn account_timed_lease(
        &mut self,
        now: Instant,
        lord_seat: &Seat,
        corp_seat: &Seat,
        lord_is_ai: bool,
        corp_is_ai: bool,
        frozen: bool,
        game_over: bool,
    ) -> TimedLeaseActions {
        let elapsed_ms = now
            .saturating_duration_since(self.last_accounting)
            .as_millis() as u64;
        self.last_accounting = now;

        let mut actions = TimedLeaseActions {
            takeover_seats: Vec::new(),
            notices: Vec::new(),
            clock_changed: false,
        };

        if self.mode != ClockMode::TimedLease || elapsed_ms == 0 || frozen || game_over {
            return actions;
        }

        let prev_lord_pause_sec = self.lord_pause_lease_ms.div_ceil(1_000);
        let prev_corp_pause_sec = self.corp_pause_lease_ms.div_ceil(1_000);
        let prev_lord_disc_sec = self.lord_disconnect_grace_ms.div_ceil(1_000);
        let prev_corp_disc_sec = self.corp_disconnect_grace_ms.div_ceil(1_000);

        // 1. Disconnect 60s grace countdown (non-refreshable except gradual recovery while online & running).
        if self.lord_disconnect_active(lord_is_ai) {
            self.lord_disconnect_grace_ms =
                self.lord_disconnect_grace_ms.saturating_sub(elapsed_ms);
            if self.lord_disconnect_grace_ms == 0 {
                actions.takeover_seats.push(lord_seat.clone());
                self.auto_paused_by_disconnect = false;
                self.lord_want_paused = false;
                actions
                    .notices
                    .push("领主席位断线已满 60 秒，系统已自动移交确定性 AI 接管".to_string());
                actions.clock_changed = true;
            }
        }
        if self.corp_disconnect_active(corp_is_ai) {
            self.corp_disconnect_grace_ms =
                self.corp_disconnect_grace_ms.saturating_sub(elapsed_ms);
            if self.corp_disconnect_grace_ms == 0 {
                actions.takeover_seats.push(corp_seat.clone());
                self.auto_paused_by_disconnect = false;
                self.corp_want_paused = false;
                actions
                    .notices
                    .push("公司席位断线已满 60 秒，系统已自动移交确定性 AI 接管".to_string());
                actions.clock_changed = true;
            }
        }

        // 2. 90s Pause lease drain while paused / wall-clock replenish while running.
        let (paused, _) = self.effective(lord_is_ai, corp_is_ai, frozen, game_over);
        let any_connected = self.lord_connected || self.corp_connected;
        if paused && any_connected && !self.auto_paused_by_disconnect {
            if self.lord_connected && !lord_is_ai && self.lord_want_paused {
                self.lord_pause_lease_ms = self.lord_pause_lease_ms.saturating_sub(elapsed_ms);
                if self.lord_pause_lease_ms == 0 {
                    self.lord_want_paused = false;
                    actions
                        .notices
                        .push("领主暂停租约（90s）已耗尽，自动解除暂停".to_string());
                    actions.clock_changed = true;
                }
            }
            if self.corp_connected && !corp_is_ai && self.corp_want_paused {
                self.corp_pause_lease_ms = self.corp_pause_lease_ms.saturating_sub(elapsed_ms);
                if self.corp_pause_lease_ms == 0 {
                    self.corp_want_paused = false;
                    actions
                        .notices
                        .push("公司暂停租约（90s）已耗尽，自动解除暂停".to_string());
                    actions.clock_changed = true;
                }
            }
        } else if !paused {
            let pause_replenish = elapsed_ms / 2;
            self.lord_pause_lease_ms =
                (self.lord_pause_lease_ms + pause_replenish).min(TIMED_LEASE_PAUSE_MS);
            self.corp_pause_lease_ms =
                (self.corp_pause_lease_ms + pause_replenish).min(TIMED_LEASE_PAUSE_MS);

            let disc_replenish = elapsed_ms / 4;
            if self.lord_connected {
                self.lord_disconnect_grace_ms =
                    (self.lord_disconnect_grace_ms + disc_replenish).min(TIMED_LEASE_DISCONNECT_MS);
            }
            if self.corp_connected {
                self.corp_disconnect_grace_ms =
                    (self.corp_disconnect_grace_ms + disc_replenish).min(TIMED_LEASE_DISCONNECT_MS);
            }
        }

        if prev_lord_pause_sec != self.lord_pause_lease_ms.div_ceil(1_000)
            || prev_corp_pause_sec != self.corp_pause_lease_ms.div_ceil(1_000)
            || prev_lord_disc_sec != self.lord_disconnect_grace_ms.div_ceil(1_000)
            || prev_corp_disc_sec != self.corp_disconnect_grace_ms.div_ceil(1_000)
        {
            actions.clock_changed = true;
        }

        actions
    }

    fn next_wakeup(
        &self,
        now: Instant,
        lord_is_ai: bool,
        corp_is_ai: bool,
        frozen: bool,
        game_over: bool,
    ) -> Option<Instant> {
        if frozen || game_over {
            return None;
        }
        let mut earliest = self.next_day_tick;

        let needs_lease_tick = self.mode == ClockMode::TimedLease
            && (self.lord_disconnect_active(lord_is_ai)
                || self.corp_disconnect_active(corp_is_ai)
                || ((self.lord_connected && !lord_is_ai && self.lord_want_paused)
                    || (self.corp_connected && !corp_is_ai && self.corp_want_paused)));

        if needs_lease_tick {
            let one_sec = now + Duration::from_secs(1);
            earliest = Some(match earliest {
                Some(t) => t.min(one_sec),
                None => one_sec,
            });
        }

        earliest
    }
}

// ============================= Dedicated OS-Thread RoomActor =============================

struct RoomActor {
    room_id: String,
    room_name: String,
    _scripts_dir: PathBuf,
    world: WorldV2,
    last_verified_world: WorldV2,
    store: V2Store,
    ai_weights: V2AiWeights,
    policy_host: V2LuaPolicyHost,
    clock: ClockController,
    lord_seat: Seat,
    corp_seat: Seat,
    lord_subs: BTreeMap<String, mpsc::UnboundedSender<ServerWsMsg>>,
    corp_subs: BTreeMap<String, mpsc::UnboundedSender<ServerWsMsg>>,
    lord_observer_subs: BTreeSet<String>,
    corp_observer_subs: BTreeSet<String>,
    prev_lord_view: SeatView,
    prev_corp_view: SeatView,
    lord_rev: u64,
    corp_rev: u64,
    next_server_seq: u64,
    last_saved_months_settled: u32,
    nonce_receipts: BTreeMap<(Seat, u64), CommandReceipt>,
    nonce_order: VecDeque<(Seat, u64)>,
    frozen_fault: Option<String>,
    shared: Arc<RwLock<RoomSharedSnapshot>>,
}

impl RoomActor {
    #[allow(clippy::too_many_arguments)]
    fn new(
        room_id: String,
        room_name: String,
        scripts_dir: PathBuf,
        world: WorldV2,
        store: V2Store,
        ai_weights: V2AiWeights,
        clock: ClockController,
        lord_seat: Seat,
        corp_seat: Seat,
        prev_lord_view: SeatView,
        prev_corp_view: SeatView,
        shared: Arc<RwLock<RoomSharedSnapshot>>,
    ) -> Self {
        let policy_host = V2LuaPolicyHost::from_compiled_with_luts(
            world.data_arc(), world.runtime_luts.clone().expect("bound room LUTs"),
        ).expect("validated room runtime must initialize with its own bundle");

        let next_server_seq = world.last_applied_seq + 1;
        let last_saved_months_settled = world.total_months_settled;
        let last_verified_world = world.clone();
        Self {
            room_id,
            room_name,
            _scripts_dir: scripts_dir,
            world,
            last_verified_world,
            store,
            ai_weights,
            policy_host,
            clock,
            lord_seat,
            corp_seat,
            lord_subs: BTreeMap::new(),
            corp_subs: BTreeMap::new(),
            lord_observer_subs: BTreeSet::new(),
            corp_observer_subs: BTreeSet::new(),
            prev_lord_view,
            prev_corp_view,
            lord_rev: 1,
            corp_rev: 1,
            next_server_seq,
            last_saved_months_settled,
            nonce_receipts: BTreeMap::new(),
            nonce_order: VecDeque::new(),
            frozen_fault: None,
            shared,
        }
    }

    async fn run(mut self, mut rx: mpsc::UnboundedReceiver<RoomMsg>) {
        loop {
            let now = Instant::now();
            self.sync_schedule(now);
            let next_wakeup = self.clock.next_wakeup(
                now,
                is_lord_ai(&self.world),
                is_corp_ai(&self.world),
                self.frozen_fault.is_some(),
                self.world.game_over_reason.is_some(),
            );

            tokio::select! {
                biased;
                maybe_msg = rx.recv() => {
                    match maybe_msg {
                        Some(msg) => {
                            if !self.handle_msg(msg) {
                                break;
                            }
                        }
                        None => break,
                    }
                }
                _ = async {
                    match next_wakeup {
                        Some(deadline) => {
                            tokio::time::sleep_until(tokio::time::Instant::from_std(deadline)).await;
                        }
                        None => std::future::pending::<()>().await,
                    }
                } => {
                    self.on_timer_wakeup();
                }
            }
        }
    }

    fn alloc_seq(&mut self) -> u64 {
        let s = self.next_server_seq;
        self.next_server_seq += 1;
        s
    }

    fn clock_payload(&self) -> ClockStatePayload {
        self.clock.snapshot(
            is_lord_ai(&self.world),
            is_corp_ai(&self.world),
            self.frozen_fault.clone(),
            self.world.game_over_reason.is_some(),
        )
    }

    fn is_paused(&self) -> bool {
        let (paused, _) = self.clock.effective(
            is_lord_ai(&self.world),
            is_corp_ai(&self.world),
            self.frozen_fault.is_some(),
            self.world.game_over_reason.is_some(),
        );
        paused
    }

    fn sync_schedule(&mut self, now: Instant) {
        self.clock.sync_tick_schedule(
            now,
            is_lord_ai(&self.world),
            is_corp_ai(&self.world),
            self.frozen_fault.is_some(),
            self.world.game_over_reason.is_some(),
        );
    }

    fn cache_receipt(&mut self, key: (Seat, u64), receipt: CommandReceipt) {
        if !self.nonce_receipts.contains_key(&key) {
            self.nonce_order.push_back(key.clone());
            while self.nonce_order.len() > MAX_NONCE_CACHE {
                if let Some(old) = self.nonce_order.pop_front() {
                    self.nonce_receipts.remove(&old);
                }
            }
        }
        self.nonce_receipts.insert(key, receipt);
    }

    fn send_to_session(&mut self, seat: &Seat, session_id: &str, msg: ServerWsMsg) {
        let subs = if seat == &self.lord_seat {
            &mut self.lord_subs
        } else {
            &mut self.corp_subs
        };
        if let Some(tx) = subs.get(session_id) {
            if tx.send(msg).is_err() {
                subs.remove(session_id);
            }
        }
    }

    fn broadcast_clock(&mut self) {
        let clock = self.clock_payload();
        if let Ok(mut snap) = self.shared.write() {
            snap.clock = clock.clone();
        }
        let msg = ServerWsMsg::ClockState { clock };
        self.lord_subs.retain(|_, tx| tx.send(msg.clone()).is_ok());
        self.corp_subs.retain(|_, tx| tx.send(msg.clone()).is_ok());
    }

    fn broadcast_error(&mut self, code: &str, message: String) {
        let msg = ServerWsMsg::Error {
            code: code.to_string(),
            message,
        };
        self.lord_subs.retain(|_, tx| tx.send(msg.clone()).is_ok());
        self.corp_subs.retain(|_, tx| tx.send(msg.clone()).is_ok());
    }

    fn build_seat_snapshot_msg(&self, seat: &Seat) -> ServerWsMsg {
        let view = if seat == &self.lord_seat {
            &self.prev_lord_view
        } else {
            &self.prev_corp_view
        };
        let rev = if seat == &self.lord_seat {
            self.lord_rev
        } else {
            self.corp_rev
        };
        let (view_val, view_hash) = serialize_view_and_hash(view);
        ServerWsMsg::Snapshot {
            rev,
            day: self.world.clock.day,
            date: self.world.clock.format_date(),
            seat: seat.clone(),
            clock: self.clock_payload(),
            view: view_val,
            view_hash,
            events: Vec::new(),
        }
    }

    /// Re-project BOTH seats concurrently via Rayon (`project_both_seats`), compute per-seat
    /// `dirty_sections`, update the shared snapshot cache, and emit tailored `Patch` (or full `Snapshot`).
    fn broadcast_seat_updates(&mut self, events: Vec<String>, force_snapshot: bool) {
        self.broadcast_seat_updates_split(events.clone(), events, force_snapshot);
    }

    fn broadcast_seat_updates_split(
        &mut self,
        lord_events: Vec<String>,
        corp_events: Vec<String>,
        force_snapshot: bool,
    ) {
        let mut lord_events: Vec<String> = lord_events
            .into_iter()
            .filter(|line| !line.contains("[CORP_ONLY]") && !line.contains("[NPC_INTERNAL]"))
            .map(|line| {
                line.replace("[LORD_ONLY] ", "")
                    .replace("[LORD_ONLY]", "")
            })
            .collect();
        let mut corp_events: Vec<String> = corp_events
            .into_iter()
            .filter(|line| !line.contains("[LORD_ONLY]") && !line.contains("[NPC_INTERNAL]"))
            .map(|line| {
                line.replace("[CORP_ONLY] ", "")
                    .replace("[CORP_ONLY]", "")
            })
            .collect();

        let (mut next_lord, mut next_corp) =
            project_both_seats(&self.world, &self.lord_seat, &self.corp_seat);
        use sc_core::v2::projection::advance_alerts;
        advance_alerts(&self.prev_lord_view, &mut next_lord, self.lord_rev + 1, &mut lord_events);
        advance_alerts(&self.prev_corp_view, &mut next_corp, self.corp_rev + 1, &mut corp_events);

        let dirty_lord = diff_seat_views(&self.prev_lord_view, &next_lord);
        let dirty_corp = diff_seat_views(&self.prev_corp_view, &next_corp);

        let (lord_val, lord_hash) = serialize_view_and_hash(&next_lord);
        let (corp_val, corp_hash) = serialize_view_and_hash(&next_corp);

        self.prev_lord_view = next_lord;
        self.prev_corp_view = next_corp;

        let day = self.world.clock.day;
        let date = self.world.clock.format_date();
        let month_index = self.world.clock.month_index();
        let clock = self.clock_payload();

        // Emit tailored Lord update (never leaks Corp private fields; zero bytes if unchanged).
        let lord_msg = if force_snapshot {
            self.lord_rev += 1;
            Some(ServerWsMsg::Snapshot {
                rev: self.lord_rev,
                day,
                date: date.clone(),
                seat: self.lord_seat.clone(),
                clock: clock.clone(),
                view: lord_val.clone(),
                view_hash: lord_hash.clone(),
                events: lord_events,
            })
        } else if !dirty_lord.is_empty() || !lord_events.is_empty() {
            match extract_dirty_sections(&lord_val, &dirty_lord) {
                Some(sections) => {
                    let base_rev = self.lord_rev;
                    self.lord_rev += 1;
                    Some(ServerWsMsg::Patch {
                        base_rev,
                        to_rev: self.lord_rev,
                        day,
                        date: date.clone(),
                        dirty_sections: dirty_lord,
                        sections,
                        events: lord_events,
                        clock: clock.clone(),
                        view_hash: lord_hash.clone(),
                    })
                }
                None => {
                    self.lord_rev += 1;
                    Some(ServerWsMsg::Snapshot {
                        rev: self.lord_rev,
                        day,
                        date: date.clone(),
                        seat: self.lord_seat.clone(),
                        clock: clock.clone(),
                        view: lord_val.clone(),
                        view_hash: lord_hash.clone(),
                        events: lord_events,
                    })
                }
            }
        } else {
            None
        };

        // Emit tailored Corp update (never leaks Lord private fields; zero bytes if unchanged).
        let corp_msg = if force_snapshot {
            self.corp_rev += 1;
            Some(ServerWsMsg::Snapshot {
                rev: self.corp_rev,
                day,
                date: date.clone(),
                seat: self.corp_seat.clone(),
                clock: clock.clone(),
                view: corp_val.clone(),
                view_hash: corp_hash.clone(),
                events: corp_events,
            })
        } else if !dirty_corp.is_empty() || !corp_events.is_empty() {
            match extract_dirty_sections(&corp_val, &dirty_corp) {
                Some(sections) => {
                    let base_rev = self.corp_rev;
                    self.corp_rev += 1;
                    Some(ServerWsMsg::Patch {
                        base_rev,
                        to_rev: self.corp_rev,
                        day,
                        date: date.clone(),
                        dirty_sections: dirty_corp,
                        sections,
                        events: corp_events,
                        clock: clock.clone(),
                        view_hash: corp_hash.clone(),
                    })
                }
                None => {
                    self.corp_rev += 1;
                    Some(ServerWsMsg::Snapshot {
                        rev: self.corp_rev,
                        day,
                        date: date.clone(),
                        seat: self.corp_seat.clone(),
                        clock: clock.clone(),
                        view: corp_val.clone(),
                        view_hash: corp_hash.clone(),
                        events: corp_events,
                    })
                }
            }
        } else {
            None
        };

        if let Ok(mut snap) = self.shared.write() {
            snap.lua_revision = self.world.rules_cfg.lua_revision;
            snap.day = day;
            snap.date = date;
            snap.month_index = month_index;
            snap.lord_rev = self.lord_rev;
            snap.corp_rev = self.corp_rev;
            snap.lord_view = lord_val;
            snap.lord_hash = lord_hash;
            snap.corp_view = corp_val;
            snap.corp_hash = corp_hash;
            snap.preview_bundle = (self.world.data_arc(), self.policy_host.luts());
            snap.corp_state_for_preview = self.world.corps.get(&self.world.player_corp_id).cloned();
            snap.clock = clock;
            snap.game_over_reason = self.world.game_over_reason.clone();
        }

        if let Some(msg) = lord_msg {
            self.lord_subs.retain(|_, tx| tx.send(msg.clone()).is_ok());
        }
        if let Some(msg) = corp_msg {
            self.corp_subs.retain(|_, tx| tx.send(msg.clone()).is_ok());
        }
    }

    /// Persist exact current live state ("走到哪存到哪") immediately after commands or ticks.
    fn persist_live_state(&mut self) {
        if let Err(err) = self
            .store
            .save_live_state_atomic(&self.world, &self.room_name)
        {
            eprintln!(
                "[room:{}] failed to persist live state day={}: {err}",
                self.room_id, self.world.clock.day
            );
        }
    }

    fn apply_system_command(&mut self, cmd: SeatCommand) -> CommandReceipt {
        let seq = self.alloc_seq();
        let env = CommandEnvelope {
            room_id: self.room_id.clone(),
            server_seq: seq,
            seat: Seat::System,
            nonce: seq,
            target_day: Some(self.world.clock.day),
            cmd,
        };
        let receipt = apply_command(&mut self.world, &env);
        self.world.last_applied_seq = self.world.last_applied_seq.max(seq);
        if let Err(err) = self.store.append_cmd_log(&self.room_id, &env, &receipt) {
            eprintln!(
                "[room:{}] failed to persist Seat::System cmd_log seq={seq}: {err}",
                self.room_id
            );
        }
        if receipt.ok {
            self.persist_live_state();
        }
        receipt
    }

    /// Only commit a rollback after recovering the matching epoch. A verified
    /// in-memory world carries its own LUTs and can survive a missing archive.
    fn verified_rollback_world(&mut self) -> Option<WorldV2> {
        let disk = self.store.load_latest_snapshot(&self.room_id).ok().flatten();
        for mut restored in disk.into_iter().chain(std::iter::once(self.last_verified_world.clone())) {
            if restored.ledger.verify_invariants().is_err() {
                continue;
            }
            if !restored.bundle_hash.is_empty() && restored.bundle_hash != self.policy_host.data().bundle_hash {
                let epoch = if restored.is_runtime_bound() && restored.data().bundle_hash == restored.bundle_hash {
                    V2LuaPolicyHost::from_compiled_with_luts(restored.data_arc(), restored.runtime_luts.clone()?).ok()
                } else {
                    self.store.load_bundle_blob(&restored.bundle_hash).ok().flatten()
                        .and_then(|blob| CompiledV2Data::from_archive_blob(&blob).ok())
                        .filter(|data| data.bundle_hash == restored.bundle_hash)
                        .and_then(|data| {
                            let luts = V2LuaRuntime::dry_run_validate(data.clone()).ok()?;
                            V2LuaPolicyHost::from_compiled_with_luts(data, luts).ok()
                        })
                };
                let Some(host) = epoch else { continue };
                self.ai_weights = V2AiWeights::from_data(&host.data().ai_weights);
                self.policy_host = host;
            }
            restored.bind_runtime(self.policy_host.data(), self.policy_host.luts());
            sc_core::v2::wild_factions::ensure_alien_ship_deck_states_migrated(&mut restored);
            return Some(restored);
        }
        None
    }

    /// Fault Containment (Claude m3): freeze clock, persist audit incident, rollback to last
    /// verified snapshot, emit critical alert + fresh verified snapshots without panicking.
    fn trigger_fault_containment(&mut self, reason: String) {
        let alert = format!(
            "CRITICAL 账本守恒/仿真保护触发：{reason}。房间时钟已冻结并回滚至最近已验证快照。"
        );
        eprintln!("[room:{}] {alert}", self.room_id);

        if let Err(err) = self.store.save_audit_incident(
            &self.room_id,
            self.world.clock.day,
            &reason,
            &self.world,
        ) {
            eprintln!(
                "[room:{}] failed to persist audit incident: {err}",
                self.room_id
            );
        }

        self.frozen_fault = Some(alert.clone());
        self.clock.next_day_tick = None;

        // Roll back to last verified snapshot (preferring SQLite, falling back to in-memory copy),
        // restoring the snapshot's exact archived `v2_bundle_blobs` epoch when available.
        let Some(restored) = self.verified_rollback_world() else {
            let error = "无法恢复已验证快照的规则版本，房间已冻结。".to_owned();
            self.frozen_fault = Some(error.clone());
            self.clock.next_day_tick = None;
            self.broadcast_error("ROLLBACK_EPOCH_UNAVAILABLE", error);
            return;
        };
        self.world = restored;
        self.last_verified_world = self.world.clone();
        self.next_server_seq = self.next_server_seq.max(self.world.last_applied_seq + 1);
        self.last_saved_months_settled = self.world.total_months_settled;
        self.persist_live_state();

        self.broadcast_error("FAULT_CONTAINMENT_ROLLBACK", alert);
        self.broadcast_seat_updates(Vec::new(), true);
    }

    /// Advance simulation by one day; returns `Ok(crossed_month)` or `Err(())` if fault containment tripped.
    /// Monthly narrative events execute strictly ONCE inside `step_day_v2_with_host` (zero duplicate Lua!).
    fn step_one_day_core(
        &mut self,
        lord_events: &mut Vec<String>,
        corp_events: &mut Vec<String>,
    ) -> Result<bool, ()> {
        let prev_month = self.world.clock.month_index();
        let prev_lord_len = lord_events.len();
        let prev_corp_len = corp_events.len();
        match step_day_v2_with_host(&mut self.world, &self.ai_weights, &mut self.policy_host, None) {
            Ok(events) => {
                let date_tag = self.world.clock.format_date();
                for raw in events {
                    let is_corp_only = raw.contains("[CORP_ONLY]");
                    let is_lord_only = raw.contains("[LORD_ONLY]");
                    let clean = raw
                        .replace("[CORP_ONLY] ", "")
                        .replace("[CORP_ONLY]", "")
                        .replace("[LORD_ONLY] ", "")
                        .replace("[LORD_ONLY]", "");
                    let stamped = format!("{date_tag} · {clean}");
                    if !is_corp_only {
                        lord_events.push(stamped.clone());
                    }
                    if !is_lord_only {
                        corp_events.push(stamped);
                    }
                }
                let new_month = self.world.clock.month_index();
                let crossed_month = new_month > prev_month
                    || self.world.total_months_settled > self.last_saved_months_settled;

                // Drain dual-seat monthly narrative briefs emitted authoritatively inside `engine.rs`.
                for brief in self.world.pending_monthly_narrative_briefs.drain(..) {
                    lord_events.push(brief.lord_msg);
                    corp_events.push(brief.corp_msg);
                }

                if let Err(inv_err) = self.world.ledger.verify_invariants() {
                    self.trigger_fault_containment(format!(
                        "day={} month={} ledger.verify_invariants() failed: {inv_err}",
                        self.world.clock.day, new_month
                    ));
                    return Err(());
                }

                // Day-boundary smart keyframe slowdown: drop any >1× speed vote down to 1×
                // whenever a stepped day emits a critical decision event (read directly from active
                // hot-reloaded `ux_and_tutorials.critical_keyframe_tags` with 0 ordinary-day VM calls!),
                // with a 15-day cooldown and explicit player-visible notice so co-op fast speed never locks up silently.
                let new_lord_evs = &lord_events[prev_lord_len..];
                let new_corp_evs = &corp_events[prev_corp_len..];
                let cur_day = self.world.clock.day;
                let (_, eff_speed) = self.clock.effective(
                    is_lord_ai(&self.world),
                    is_corp_ai(&self.world),
                    self.frozen_fault.is_some(),
                    self.world.game_over_reason.is_some(),
                );
                if eff_speed > MIN_SPEED
                    && (self.clock.last_keyframe_slowdown_day == 0
                        || cur_day >= self.clock.last_keyframe_slowdown_day.saturating_add(15))
                    && (!new_lord_evs.is_empty() || !new_corp_evs.is_empty())
                {
                    let tags = &self.world.data().ux_and_tutorials.critical_keyframe_tags;
                    let has_critical_keyframe = new_lord_evs
                        .iter()
                        .chain(new_corp_evs.iter())
                        .any(|ev| tags.iter().any(|t| !t.is_empty() && ev.contains(t.as_str())));
                    if has_critical_keyframe && self.clock.drop_speed_to_baseline() {
                        self.clock.last_keyframe_slowdown_day = cur_day;
                        let notice = format!(
                            "{} · ⏱ 触发关键决策事件，时间流速已自动降至 1×（可随时重新提速）",
                            self.world.clock.format_date()
                        );
                        lord_events.push(notice.clone());
                        corp_events.push(notice);
                    }
                }

                if crossed_month {
                    if let Err(err) = self
                        .store
                        .save_snapshot_atomic(&self.world, &self.room_name)
                    {
                        eprintln!(
                            "[room:{}] failed to persist monthly snapshot month={new_month}: {err}",
                            self.room_id
                        );
                    }
                    self.last_verified_world = self.world.clone();
                    self.last_saved_months_settled = self.world.total_months_settled;
                }
                Ok(crossed_month)
            }
            Err(core_err) => {
                self.trigger_fault_containment(format!(
                    "day={} step_day_v2 error: {core_err}",
                    self.world.clock.day
                ));
                Err(())
            }
        }
    }

    fn process_timed_lease_accounting(&mut self, now: Instant) -> bool {
        let actions = self.clock.account_timed_lease(
            now,
            &self.lord_seat,
            &self.corp_seat,
            is_lord_ai(&self.world),
            is_corp_ai(&self.world),
            self.frozen_fault.is_some(),
            self.world.game_over_reason.is_some(),
        );

        let mut switched = false;
        for seat in actions.takeover_seats {
            let _ = self.apply_system_command(SeatCommand::SystemSwitchController {
                seat,
                controller: ControllerKind::Ai {
                    profile: "balanced".to_string(),
                },
                reason: "timed_lease_disconnect_60s".to_string(),
            });
            switched = true;
        }

        if switched || !actions.notices.is_empty() {
            self.broadcast_seat_updates(actions.notices, false);
            true
        } else {
            actions.clock_changed
        }
    }

    fn on_timer_wakeup(&mut self) {
        let now = Instant::now();
        if self.process_timed_lease_accounting(now) {
            self.broadcast_clock();
        }

        let (paused, _speed) = self.clock.effective(
            is_lord_ai(&self.world),
            is_corp_ai(&self.world),
            self.frozen_fault.is_some(),
            self.world.game_over_reason.is_some(),
        );
        if paused {
            self.clock.next_day_tick = None;
            return;
        }

        if self.clock.next_day_tick.is_some_and(|t| now >= t) {
            let prev_want = (self.clock.lord_want_speed, self.clock.corp_want_speed);
            let mut lord_events = Vec::new();
            let mut corp_events = Vec::new();
            if let Ok(crossed_month) =
                self.step_one_day_core(&mut lord_events, &mut corp_events)
            {
                let (_, cur_eff_speed) = self.clock.effective(
                    is_lord_ai(&self.world),
                    is_corp_ai(&self.world),
                    self.frozen_fault.is_some(),
                    self.world.game_over_reason.is_some(),
                );
                // Persist immediately at slow/medium speeds (1x-5x) or on month boundaries;
                // at high cruise speeds (20x/100x = 50ms/10ms per day), checkpoint every 15 sim-days
                // to avoid 100 full WorldV2 JSON SQLite writes/sec choking the RoomActor thread.
                if crossed_month || cur_eff_speed <= 3 || self.world.clock.day % 15 == 0 {
                    self.persist_live_state();
                }
                self.broadcast_seat_updates_split(lord_events, corp_events, crossed_month);
            }
            if (self.clock.lord_want_speed, self.clock.corp_want_speed) != prev_want {
                self.broadcast_clock();
            }
            let (eff_paused, eff_speed) = self.clock.effective(
                is_lord_ai(&self.world),
                is_corp_ai(&self.world),
                self.frozen_fault.is_some(),
                self.world.game_over_reason.is_some(),
            );
            if !eff_paused {
                self.clock.next_day_tick = Some(Instant::now() + speed_interval(eff_speed));
            } else {
                self.clock.next_day_tick = None;
            }
        }
    }

    /// Unified authoritative command execution path shared identically by WebSocket UI
    /// and headless HTTP CLI callers. Broadcasts live seat diffs to all connected browsers.
    fn execute_seat_command(
        &mut self,
        seat: Seat,
        nonce: u64,
        target_day: Option<u64>,
        cmd: SeatCommand,
        cli_sync_notice: bool,
    ) -> CommandReceipt {
        let key = (seat.clone(), nonce);
        if let Some(cached) = self.nonce_receipts.get(&key).cloned() {
            return cached;
        }

        if let Some(ref err) = self.frozen_fault {
            return CommandReceipt {
                server_seq: 0,
                nonce,
                day: self.world.clock.day,
                ok: false,
                message: format!("房间已冻结，请先回滚恢复：{err}"),
            };
        }

        let seq = self.alloc_seq();
        let env = CommandEnvelope {
            room_id: self.room_id.clone(),
            server_seq: seq,
            seat: seat.clone(),
            nonce,
            target_day,
            cmd,
        };

        let receipt = if !env.cmd.allowed_for(&seat) {
            CommandReceipt {
                server_seq: seq,
                nonce,
                day: self.world.clock.day,
                ok: false,
                message: "权限拒绝：该命令不属于当前席位".to_string(),
            }
        } else {
            apply_command(&mut self.world, &env)
        };

        if let Err(inv_err) = self.world.ledger.verify_invariants() {
            self.trigger_fault_containment(format!(
                "command seq={seq} violated ledger invariants: {inv_err}"
            ));
            return CommandReceipt {
                server_seq: seq,
                nonce,
                day: self.world.clock.day,
                ok: false,
                message: format!("命令触发账本守恒保护并已回滚: {inv_err}"),
            };
        }

        self.world.last_applied_seq = self.world.last_applied_seq.max(seq);
        if let Err(err) = self.store.append_cmd_log(&self.room_id, &env, &receipt) {
            eprintln!(
                "[room:{}] failed to persist cmd_log seq={seq}: {err}",
                self.room_id
            );
        }
        if receipt.ok {
            self.persist_live_state();
        }
        self.cache_receipt(key, receipt.clone());

        let mut lord_events = Vec::new();
        let mut corp_events = Vec::new();
        if cli_sync_notice && receipt.ok && !receipt.message.is_empty() {
            let notice = format!("【CLI同步】{}", receipt.message);
            if seat == self.lord_seat {
                lord_events.push(notice);
            } else if seat == self.corp_seat {
                corp_events.push(notice);
            }
        }
        self.broadcast_seat_updates_split(lord_events, corp_events, false);
        receipt
    }

    /// Unified authoritative step-days execution path shared by WebSocket UI and headless CLI.
    fn execute_step_days(
        &mut self,
        seat: &Seat,
        days: u32,
        pause_first: bool,
    ) -> Result<SyncStepResp, (String, String)> {
        if let Some(ref err) = self.frozen_fault {
            return Err(("ROOM_FROZEN".to_string(), err.clone()));
        }
        if !self.is_paused() {
            if pause_first {
                self.clock.lord_want_paused = true;
                self.clock.corp_want_paused = true;
                self.clock.next_day_tick = None;
                self.broadcast_clock();
            } else {
                return Err((
                    "NOT_PAUSED".to_string(),
                    "仅在暂停状态下允许步进推演 (StepDays)；CLI 可加 --pause 先暂停".to_string(),
                ));
            }
        }
        let from_day = self.world.clock.day;
        let steps = days.clamp(1, MAX_STEP_DAYS);
        let mut lord_events = Vec::new();
        let mut corp_events = Vec::new();
        let mut any_month_crossed = false;
        for _ in 0..steps {
            match self.step_one_day_core(&mut lord_events, &mut corp_events) {
                Ok(crossed) => {
                    if crossed {
                        any_month_crossed = true;
                    }
                    if self.world.game_over_reason.is_some() {
                        break;
                    }
                }
                Err(()) => {
                    return Err((
                        "FAULT_CONTAINMENT".to_string(),
                        self.frozen_fault
                            .clone()
                            .unwrap_or_else(|| "推演触发守恒保护并已回滚".to_string()),
                    ));
                }
            }
        }
        self.persist_live_state();
        let caller_events = if seat == &self.lord_seat {
            lord_events.clone()
        } else {
            corp_events.clone()
        };
        self.broadcast_seat_updates_split(lord_events, corp_events, any_month_crossed);
        Ok(SyncStepResp {
            ok: true,
            from_day,
            to_day: self.world.clock.day,
            date: self.world.clock.format_date(),
            month_index: self.world.clock.month_index(),
            events: caller_events,
            clock: self.clock_payload(),
            game_over_reason: self.world.game_over_reason.clone(),
        })
    }

    fn apply_clock_vote(&mut self, seat: &Seat, paused: bool, speed: u8) -> ClockStatePayload {
        let now = Instant::now();
        self.process_timed_lease_accounting(now);
        let is_lord = seat == &self.lord_seat;
        self.clock.set_vote(is_lord, paused, speed);
        let (eff_paused, eff_speed) = self.clock.effective(
            is_lord_ai(&self.world),
            is_corp_ai(&self.world),
            self.frozen_fault.is_some(),
            self.world.game_over_reason.is_some(),
        );
        if eff_paused {
            self.clock.next_day_tick = None;
        } else {
            self.clock.next_day_tick = Some(now + speed_interval(eff_speed));
        }
        self.broadcast_clock();
        self.clock_payload()
    }

    fn apply_toggle_ai(&mut self, target_seat: Seat, enabled: bool, reason: String) -> ClockStatePayload {
        self.process_timed_lease_accounting(Instant::now());
        let controller = if enabled {
            ControllerKind::Ai {
                profile: "balanced".to_string(),
            }
        } else {
            ControllerKind::Human { session_id: None }
        };
        let _ = self.apply_system_command(SeatCommand::SystemSwitchController {
            seat: target_seat,
            controller,
            reason,
        });
        if enabled {
            self.clock.auto_paused_by_disconnect = false;
        }
        self.broadcast_clock();
        self.broadcast_seat_updates(Vec::new(), false);
        self.clock_payload()
    }

    fn handle_msg(&mut self, msg: RoomMsg) -> bool {
        match msg {
            RoomMsg::Subscribe {
                seat,
                session_id,
                observer,
                tx,
                reply,
            } => {
                self.process_timed_lease_accounting(Instant::now());
                let is_lord = seat == self.lord_seat;
                if observer {
                    if is_lord {
                        self.lord_observer_subs.insert(session_id.clone());
                    } else {
                        self.corp_observer_subs.insert(session_id.clone());
                    }
                    let snap_msg = self.build_seat_snapshot_msg(&seat);
                    let _ = reply.send(snap_msg);
                    if is_lord {
                        self.lord_subs.insert(session_id, tx);
                    } else {
                        self.corp_subs.insert(session_id, tx);
                    }
                    return true;
                }

                let was_ai = if is_lord {
                    is_lord_ai(&self.world)
                } else {
                    is_corp_ai(&self.world)
                };

                self.clock.on_seat_connected(is_lord);

                // If seat was AI-controlled (e.g. after TimedLease takeover or solo-AI start),
                // connecting as human reclaims control via logged `Seat::System` command BEFORE
                // registering the new subscriber so peers get a clean Patch and newcomer gets a fresh Snapshot.
                if was_ai {
                    let _ = self.apply_system_command(SeatCommand::SystemSwitchController {
                        seat: seat.clone(),
                        controller: ControllerKind::Human {
                            session_id: Some(session_id.clone()),
                        },
                        reason: "human_ws_connected".to_string(),
                    });
                    self.broadcast_seat_updates(Vec::new(), false);
                }

                let snap_msg = self.build_seat_snapshot_msg(&seat);
                let _ = reply.send(snap_msg);

                if is_lord {
                    self.lord_subs.insert(session_id, tx);
                } else {
                    self.corp_subs.insert(session_id, tx);
                }
                self.broadcast_clock();
            }

            RoomMsg::Unsubscribe { seat, session_id } => {
                self.process_timed_lease_accounting(Instant::now());
                let is_lord = seat == self.lord_seat;
                let was_observer = if is_lord {
                    self.lord_subs.remove(&session_id);
                    self.lord_observer_subs.remove(&session_id)
                } else {
                    self.corp_subs.remove(&session_id);
                    self.corp_observer_subs.remove(&session_id)
                };
                if was_observer {
                    return true;
                }
                let active_non_obs = if is_lord {
                    self.lord_subs
                        .keys()
                        .filter(|k| !self.lord_observer_subs.contains(*k))
                        .count()
                } else {
                    self.corp_subs
                        .keys()
                        .filter(|k| !self.corp_observer_subs.contains(*k))
                        .count()
                };
                if active_non_obs == 0 {
                    let seat_is_ai = if is_lord {
                        is_lord_ai(&self.world)
                    } else {
                        is_corp_ai(&self.world)
                    };
                    self.clock.on_seat_disconnected(is_lord, seat_is_ai);
                    self.broadcast_clock();
                }
            }

            RoomMsg::SubmitCmd {
                session_id,
                seat,
                nonce,
                target_day,
                cmd,
            } => {
                let receipt = self.execute_seat_command(seat.clone(), nonce, target_day, cmd, false);
                self.send_to_session(&seat, &session_id, ServerWsMsg::CmdAck { receipt });
            }

            RoomMsg::SubmitCmdSync {
                seat,
                nonce,
                target_day,
                cmd,
                reply,
            } => {
                let is_lord = seat == self.lord_seat;
                let receipt = self.execute_seat_command(seat, nonce, target_day, cmd, true);
                let rev = if is_lord { self.lord_rev } else { self.corp_rev };
                let _ = reply.send(SyncCmdResp {
                    receipt,
                    day: self.world.clock.day,
                    date: self.world.clock.format_date(),
                    rev,
                    clock: self.clock_payload(),
                });
            }

            RoomMsg::ClockVote {
                seat,
                paused,
                speed,
            } => {
                let _ = self.apply_clock_vote(&seat, paused, speed);
            }

            RoomMsg::ClockVoteSync {
                seat,
                paused,
                speed,
                reply,
            } => {
                let clock = self.apply_clock_vote(&seat, paused, speed);
                let _ = reply.send(clock);
            }

            RoomMsg::Explain { seat, kind, id, reply } => {
                let view = if seat == self.lord_seat { &self.prev_lord_view }
                    else if seat == self.corp_seat { &self.prev_corp_view }
                    else { return true; };
                let _ = reply.send(sc_core::v2::projection::explain(view, &self.world, &kind, &id));
            }
            RoomMsg::RequestSnapshot { seat, session_id } => {
                let snap_msg = self.build_seat_snapshot_msg(&seat);
                self.send_to_session(&seat, &session_id, snap_msg);
            }

            RoomMsg::ToggleAi {
                target_seat,
                enabled,
                reason,
            } => {
                let _ = self.apply_toggle_ai(target_seat, enabled, reason);
            }

            RoomMsg::ToggleAiSync {
                target_seat,
                enabled,
                reason,
                reply,
            } => {
                let clock = self.apply_toggle_ai(target_seat, enabled, reason);
                let _ = reply.send(clock);
            }

            RoomMsg::SwitchController {
                seat,
                controller,
                reason,
            } => {
                let _ = self.apply_system_command(SeatCommand::SystemSwitchController {
                    seat,
                    controller,
                    reason,
                });
                self.broadcast_clock();
                self.broadcast_seat_updates(Vec::new(), false);
            }

            RoomMsg::StepDays {
                session_id,
                seat,
                days,
            } => {
                if let Err((code, message)) = self.execute_step_days(&seat, days, false) {
                    if code != "FAULT_CONTAINMENT" {
                        self.send_to_session(&seat, &session_id, ServerWsMsg::Error { code, message });
                    }
                }
            }

            RoomMsg::StepDaysSync {
                seat,
                days,
                pause_first,
                reply,
            } => {
                let res = self
                    .execute_step_days(&seat, days, pause_first)
                    .map_err(|(_, msg)| msg);
                let _ = reply.send(res);
            }

            RoomMsg::PreviewWargearLoadout {
                seat,
                warrior_id,
                slot_items,
                reply,
            } => {
                let resp = sc_core::v2::vanguard::preview_wargear_loadout(
                    &self.world,
                    &seat,
                    &warrior_id,
                    &slot_items,
                );
                let _ = reply.send(resp);
            }

            RoomMsg::UpdateRules {
                rules,
                weights,
                data,
                luts,
                prep_reply,
                decision_rx,
                done_reply,
            } => {
                if matches!(
                    decision_rx.try_recv(),
                    Ok(false) | Err(std::sync::mpsc::TryRecvError::Disconnected)
                ) {
                    let _ = prep_reply.send(Err("热重载批次已中止".to_string()));
                    return true;
                }
                let rev = rules.lua_revision;
                if rev < self.world.rules_cfg.lua_revision {
                    let _ = prep_reply.send(Ok(()));
                    let should_commit = matches!(decision_rx.recv(), Ok(true));
                    let _ = done_reply.send(Ok(should_commit));
                    return true;
                }
                let new_host = match V2LuaPolicyHost::from_compiled_with_luts(
                    data.clone(),
                    luts.clone(),
                ) {
                    Ok(h) => h,
                    Err(err) => {
                        let msg = format!(
                            "[room:{}] refused UpdateRules rev={rev} due to PolicyHost init failure: {err}",
                            self.room_id
                        );
                        eprintln!("{msg}");
                        let _ = prep_reply.send(Err(msg));
                        return true;
                    }
                };
                let prev_world = self.world.clone();
                let prev_weights = self.ai_weights.clone();

                // Phase 1 (Prepare): stage in memory, snapshot the exact pre-existing `(room_id, staged_epoch_seq)`
                // row (preserving any accepted epoch history across snapshot rewinds!), and persist SQLite WITHOUT
                // swapping `policy_host`, WITHOUT updating `shared` / WS, and WITHOUT resuming actor processing!
                update_runtime_bundle_v2(&mut self.world, data.clone(), luts, rules);
                self.ai_weights = weights;
                let staged_epoch_seq = self.world.script_epoch.max(1);
                let staged_bundle_hash = data.bundle_hash.clone();

                let (prev_row_at_staged_seq, had_staged_blob_before) = match (
                    self.store.get_room_epoch_row(&self.room_id, staged_epoch_seq),
                    self.store.has_bundle_blob(&staged_bundle_hash),
                ) {
                    (Ok(row), Ok(had_blob)) => (row, had_blob),
                    (Err(err), _) | (_, Err(err)) => {
                        self.world = prev_world;
                        self.ai_weights = prev_weights;
                        let msg = format!(
                            "[room:{}] failed reading SQLite epoch metadata before hot-reload: {err}",
                            self.room_id
                        );
                        eprintln!("{msg}");
                        let _ = prep_reply.send(Err(msg));
                        return true;
                    }
                };

                if let Err(err) = self
                    .store
                    .save_live_state_with_bundle_atomic(&self.world, &self.room_name, &data)
                {
                    self.world = prev_world;
                    self.ai_weights = prev_weights;
                    let msg = format!(
                        "[room:{}] failed to persist hot-reload epoch: {err}",
                        self.room_id
                    );
                    eprintln!("{msg}");
                    let _ = prep_reply.send(Err(msg));
                    return true;
                }

                // Hold barrier inside `UpdateRules` driven strictly by coordinator's `dec_tx`
                // (RAII-dropped on coordinator timeout/exit — zero actor self-timeout split-brain!).
                let should_commit = if prep_reply.send(Ok(())).is_err() {
                    false
                } else {
                    matches!(decision_rx.recv(), Ok(true))
                };

                if should_commit {
                    self.policy_host = new_host;
                    self.broadcast_seat_updates(Vec::new(), false);
                    let msg = ServerWsMsg::LuaReloaded { revision: rev };
                    self.lord_subs.retain(|_, tx| tx.send(msg.clone()).is_ok());
                    self.corp_subs.retain(|_, tx| tx.send(msg.clone()).is_ok());
                    let _ = done_reply.send(Ok(true));
                } else {
                    // Exact pre-reload restoration (`script_epoch` and `law_epoch` untouched!)
                    // + exact single-row restoration/purge of `(room_id, staged_epoch_seq)` in SQLite.
                    self.world = prev_world;
                    self.ai_weights = prev_weights;
                    let res = self
                        .store
                        .rollback_staged_reload_atomic(
                            &self.world,
                            &self.room_name,
                            prev_row_at_staged_seq.as_ref(),
                            staged_epoch_seq,
                            &staged_bundle_hash,
                            had_staged_blob_before,
                        )
                        .map(|()| false)
                        .map_err(|e| {
                            format!(
                                "[room:{}] failed to purge aborted hot-reload epoch from SQLite: {e}",
                                self.room_id
                            )
                        });
                    let _ = done_reply.send(res);
                }
            }

            RoomMsg::QuoteShipBuild {
                corp_id,
                blueprint_id,
                contract_id,
                deployment_mode,
                channel,
                reply,
            } => {
                let q = sc_core::v2::corp_industry::quote_ship_build_jit(
                    &self.world,
                    &corp_id,
                    &blueprint_id,
                    contract_id.as_deref(),
                    deployment_mode.as_deref(),
                    channel,
                );
                let _ = reply.send(q);
            }

            RoomMsg::PreviewShipInteriorRefit {
                seat,
                ship_id,
                cell_fitouts,
                preset_id,
                reply,
            } => {
                let resp = sc_core::v2::ship_blocks::preview_ship_interior_refit(
                    &self.world,
                    &seat,
                    &ship_id,
                    cell_fitouts.as_ref(),
                    preset_id.as_deref(),
                );
                let _ = reply.send(resp);
            }

            RoomMsg::PreviewSociety {
                seat,
                cmd,
                horizon_months,
                reply,
            } => {
                let res = match seat {
                    Seat::Lord { polity_id } => {
                        let obs = sc_core::v2::society::academy::build_seat_observation(
                            &self.world,
                            &polity_id,
                        );
                        let data = self.world.data_arc();
                        sc_core::v2::society::academy::preview_society(
                            &data,
                            &obs,
                            &cmd,
                            horizon_months,
                        )
                        .map_err(|e| e.to_string())
                    }
                    _ => Err("仅领主席位可调用社会科学院预演接口".to_string()),
                };
                let _ = reply.send(res);
            }

            RoomMsg::RollbackLastVerified { reason } => {
                let Some(restored) = self.verified_rollback_world() else {
                    let error = "无法恢复已验证快照的规则版本，房间已冻结。".to_owned();
                    self.frozen_fault = Some(error.clone());
                    self.clock.next_day_tick = None;
                    self.broadcast_error("ROLLBACK_EPOCH_UNAVAILABLE", error);
                    return true;
                };
                self.world = restored;
                self.last_verified_world = self.world.clone();
                self.next_server_seq = self.next_server_seq.max(self.world.last_applied_seq + 1);
                self.last_saved_months_settled = self.world.total_months_settled;
                self.frozen_fault = None;
                self.clock.lord_want_paused = true;
                self.clock.corp_want_paused = true;
                self.clock.next_day_tick = None;
                self.persist_live_state();
                self.broadcast_seat_updates(vec![format!("已回滚至最近验证快照 ({reason})")], true);
            }

            RoomMsg::Shutdown => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coop_flexible_clock_uses_min_speed_and_any_pause() {
        let mut c = ClockController::new(ClockMode::CoopFlexible);
        c.on_seat_connected(true);
        c.on_seat_connected(false);

        // Starts paused until both unpause.
        assert_eq!(c.effective(false, false, false, false), (true, 1));

        c.set_vote(true, false, 4);
        assert_eq!(c.effective(false, false, false, false), (true, 1));

        c.set_vote(false, false, 2);
        assert_eq!(c.effective(false, false, false, false), (false, 2));

        // Lord pausing immediately pauses the room.
        c.set_vote(true, true, 5);
        assert_eq!(c.effective(false, false, false, false), (true, 2));

        // Both offline always freezes the clock.
        c.on_seat_disconnected(true, false);
        c.on_seat_disconnected(false, false);
        assert_eq!(c.effective(false, false, false, false), (true, 1));
    }

    #[test]
    fn timed_lease_expires_pause_and_triggers_disconnect_takeover() {
        let mut c = ClockController::new(ClockMode::TimedLease);
        let lord = Seat::Lord {
            polity_id: "polity_0".into(),
        };
        let corp = Seat::Corp {
            corp_id: "corp_0".into(),
        };

        c.on_seat_connected(true);
        c.on_seat_connected(false);
        c.set_vote(true, true, 2);
        c.set_vote(false, false, 3);

        // Drain 90s pause lease for Lord.
        let t1 = c.last_accounting + Duration::from_secs(91);
        let act = c.account_timed_lease(t1, &lord, &corp, false, false, false, false);
        assert!(!c.lord_want_paused);
        assert_eq!(c.lord_pause_lease_ms, 0);
        assert!(act.clock_changed);
        assert_eq!(c.effective(false, false, false, false), (false, 2));

        // Disconnect Corp and advance 61s -> triggers Seat::System AI takeover.
        c.on_seat_disconnected(false, false);
        assert!(c.auto_paused_by_disconnect);
        let t2 = c.last_accounting + Duration::from_secs(61);
        let act2 = c.account_timed_lease(t2, &lord, &corp, false, false, false, false);
        assert_eq!(act2.takeover_seats, vec![corp]);
        assert!(!c.auto_paused_by_disconnect);
    }

    #[test]
    fn constant_time_token_equality_and_secret_generation() {
        let a = generate_secret_hex(16);
        let b = generate_secret_hex(16);
        assert_eq!(a.len(), 32);
        assert_eq!(b.len(), 32);
        assert_ne!(a, b);
        assert!(constant_time_eq(&a, &a));
        assert!(!constant_time_eq(&a, &b));
        assert!(!constant_time_eq("abc", "abcd"));
    }

    fn test_scripts_dir() -> PathBuf {
        std::env::var_os("CARGO_MANIFEST_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")))
            .join("../../scripts")
    }

    #[test]
    fn room_manager_restores_persisted_rooms_and_tokens_across_restart() {
        let tmp_db = std::env::temp_dir().join(format!(
            "sc_room_restore_{}.sqlite",
            generate_secret_hex(8)
        ));
        let scripts_dir = test_scripts_dir();

        let created = {
            let mgr = RoomManager::new(tmp_db.clone(), scripts_dir.clone());
            let resp = mgr
                .create_room(CreateRoomReq {
                    name: "重启恢复测试房".into(),
                    map_seed: Some("restore_seed_42".into()),
                    system_count: 30,
                    empire_count: 3,
                    clock_mode: ClockMode::TimedLease,
                    ..Default::default()
                })
                .unwrap();
            assert_eq!(mgr.list_rooms().len(), 1);
            resp
        };

        // Simulate full server process restart with a brand-new RoomManager pointing at the same SQLite DB.
        {
            let mgr2 = RoomManager::new(tmp_db.clone(), scripts_dir);
            let rooms = mgr2.list_rooms();
            assert_eq!(rooms.len(), 1);
            assert_eq!(rooms[0].room_id, created.room_id);
            assert_eq!(rooms[0].name, "重启恢复测试房");
            assert_eq!(rooms[0].clock_mode, ClockMode::TimedLease);
            assert!(mgr2
                .resolve_token(&created.room_id, &created.lord_token)
                .is_some());
            assert!(mgr2
                .resolve_token(&created.room_id, &created.corp_token)
                .is_some());
            assert!(mgr2.resolve_token(&created.room_id, "wrong_token").is_none());
        }

        let _ = std::fs::remove_file(&tmp_db);
        let _ = std::fs::remove_file(format!("{}-wal", tmp_db.display()));
        let _ = std::fs::remove_file(format!("{}-shm", tmp_db.display()));
    }

    #[test]
    fn room_manager_restores_exact_mid_month_day_and_commands_across_restart() {
        let tmp_db = std::env::temp_dir().join(format!(
            "sc_room_midmonth_{}.sqlite",
            generate_secret_hex(8)
        ));
        let scripts_dir = test_scripts_dir();

        let created = {
            let mgr = RoomManager::new(tmp_db.clone(), scripts_dir.clone());
            let resp = mgr
                .create_room(CreateRoomReq {
                    name: "月中即时存盘测试房".into(),
                    map_seed: Some("mid_month_seed_77".into()),
                    system_count: 30,
                    empire_count: 3,
                    clock_mode: ClockMode::CoopFlexible,
                    ..Default::default()
                })
                .unwrap();
            let handle = mgr.get_room_handle(&resp.room_id).unwrap();
            let lord_seat = handle.lord_seat();

            // 1. Apply a mid-month Lord command (PollTax -> VeryHigh)
            handle
                .send(RoomMsg::SubmitCmd {
                    session_id: "sess_test".into(),
                    seat: lord_seat.clone(),
                    nonce: 1,
                    target_day: None,
                    cmd: SeatCommand::SetPollTaxTier {
                        tier: sc_core::v2::types::PollTaxTier::VeryHigh,
                    },
                })
                .unwrap();

            // 2. Step exactly 17 days (mid-month: NOT a month boundary!)
            handle
                .send(RoomMsg::StepDays {
                    session_id: "sess_test".into(),
                    seat: lord_seat,
                    days: 17,
                })
                .unwrap();

            // Wait for RoomActor thread to flush live state to SQLite.
            for _ in 0..80 {
                if let Ok(snap) = mgr.get_seat_snapshot(&resp.room_id, &resp.lord_token) {
                    if snap.get("day").and_then(|v| v.as_u64()) == Some(17) {
                        break;
                    }
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            let pre = mgr
                .get_seat_snapshot(&resp.room_id, &resp.lord_token)
                .unwrap();
            assert_eq!(pre["day"].as_u64(), Some(17));
            assert_eq!(pre["view"]["fiscal"]["poll_tax_tier"], "very_high");
            let _ = handle.send(RoomMsg::Shutdown);
            std::thread::sleep(Duration::from_millis(40));
            resp
        };

        // Restart RoomManager pointing at the same SQLite DB -> MUST recover exact Day 17 & PollTax!
        {
            let mgr2 = RoomManager::new(tmp_db.clone(), scripts_dir);
            let post = mgr2
                .get_seat_snapshot(&created.room_id, &created.lord_token)
                .unwrap();
            assert_eq!(post["day"].as_u64(), Some(17));
            assert_eq!(post["view"]["fiscal"]["poll_tax_tier"], "very_high");
            assert!(mgr2
                .resolve_token(&created.room_id, &created.corp_token)
                .is_some());
        }

        let _ = std::fs::remove_file(&tmp_db);
        let _ = std::fs::remove_file(format!("{}-wal", tmp_db.display()));
        let _ = std::fs::remove_file(format!("{}-shm", tmp_db.display()));
    }

    #[test]
    fn monthly_lua_events_deliver_dual_briefs_and_shift_market_prices() {
        let scripts_dir = test_scripts_dir();
        let spec = GalaxySpec {
            map_seed: "lua_evt_test_seed".into(),
            system_count: 30,
            empire_count: 3,
            use_static_test_map: false,
        };
        let (rules, weights) = load_v2_rules_helper(&scripts_dir).unwrap();
        let world = sc_core::v2::engine::new_world_v2(
            "room_evt".into(),
            &spec,
            "中央帝国".into(),
            "国家船厂".into(),
            false,
            false,
            rules,
        )
        .unwrap();
        let lord_seat = Seat::Lord {
            polity_id: world.player_polity_id.clone(),
        };
        let corp_seat = Seat::Corp {
            corp_id: world.player_corp_id.clone(),
        };
        let (init_lord, init_corp) = project_both_seats(&world, &lord_seat, &corp_seat);
        let (lv, lh) = serialize_view_and_hash(&init_lord);
        let (cv, ch) = serialize_view_and_hash(&init_corp);
        let clock_ctrl = ClockController::new(ClockMode::CoopFlexible);
        let init_clock = clock_ctrl.snapshot(false, false, None, false);
        let shared = Arc::new(RwLock::new(RoomSharedSnapshot {
            preview_bundle: (world.data_arc(), world.runtime_luts.clone().expect("bound preview")),
            lua_revision: world.rules_cfg.lua_revision,
            day: 0,
            date: world.clock.format_date(),
            month_index: 0,
            lord_rev: 1,
            corp_rev: 1,
            lord_view: lv,
            lord_hash: lh,
            corp_view: cv,
            corp_hash: ch,
            corp_state_for_preview: None,
            clock: init_clock,
            game_over_reason: None,
        }));
        let store = V2Store::open_in_memory().unwrap();
        let mut actor = RoomActor::new(
            "room_evt".into(),
            "Event Test".into(),
            scripts_dir,
            world,
            store,
            weights,
            clock_ctrl,
            lord_seat,
            corp_seat,
            init_lord,
            init_corp,
            shared,
        );

        let mut fired_dual = false;
        let mut shifted_market = false;
        let pid = actor.world.player_polity_id.clone();

        for _month in 1..=36 {
            for _day in 0..30 {
                let mut l_ev = Vec::new();
                let mut c_ev = Vec::new();
                let before_prices = actor.world.markets.domestic[&pid].prices.clone();
                let crossed = actor.step_one_day_core(&mut l_ev, &mut c_ev).unwrap();
                if crossed {
                    let l_evt = l_ev.iter().find(|s| s.contains("【月度事件】"));
                    let c_evt = c_ev.iter().find(|s| s.contains("【月度事件】"));
                    if let (Some(lm), Some(cm)) = (l_evt, c_evt) {
                        assert_ne!(lm, cm, "Lord and Corp should receive role-specific briefs");
                        fired_dual = true;
                        let dom = &actor.world.markets.domestic[&pid];
                        let any_seeded = dom.monthly_supply.values().any(|v| v.raw() > 0)
                            || dom.monthly_demand.values().any(|v| v.raw() > 0)
                            || dom.prices != before_prices;
                        if any_seeded {
                            shifted_market = true;
                        }
                        break;
                    }
                }
            }
            if fired_dual && shifted_market {
                break;
            }
        }
        assert!(fired_dual, "expected at least one v2_events.lua monthly event within 36 months");
        assert!(shifted_market, "expected Lua monthly event to actually shift market prices or next-month supply/demand");
        actor.world.ledger.verify_invariants().unwrap();
    }

    #[tokio::test]
    async fn http_sync_cmd_and_step_broadcast_live_patch_to_ws_subscribers_and_copilot_join() {
        let db_path = std::env::temp_dir().join(format!(
            "sc_sync_cli_test_{}.sqlite",
            generate_secret_hex(6)
        ));
        let scripts_dir = test_scripts_dir();
        let mgr = RoomManager::new(db_path.clone(), scripts_dir);
        let created = mgr
            .create_room(CreateRoomReq {
                name: "CLI Sync Test".into(),
                map_seed: Some("cli_sync_seed_42".into()),
                system_count: 30,
                empire_count: 3,
                use_static_test_map: false,
                lord_name: "测试帝国".into(),
                corp_name: "测试公司".into(),
                lord_is_ai: false,
                corp_is_ai: true,
                lord_tutorial: false,
                clock_mode: ClockMode::CoopFlexible,
            })
            .unwrap();

        let lord_auth = mgr.resolve_token(&created.room_id, &created.lord_token).unwrap();
        let corp_auth = mgr.resolve_token(&created.room_id, &created.corp_token).unwrap();

        for (token, key, allowed) in [
            (&created.lord_token, "treasury", true),
            (&created.corp_token, "treasury", false),
            (&created.lord_token, "cash", false),
            (&created.corp_token, "cash", true),
            (&String::from("invalid"), "cash", false),
        ] {
            assert_eq!(mgr.explain(&created.room_id, token, "kpi".into(), key.into()).await.is_some(), allowed);
        }

        // 1. Connect a simulated Web UI browser on the Lord seat AND an observer CLI watcher on Corp.
        let (lord_tx, mut lord_rx) = mpsc::unbounded_channel();
        let (lord_snap_tx, lord_snap_rx) = oneshot::channel();
        lord_auth
            .handle
            .send(RoomMsg::Subscribe {
                seat: lord_auth.seat.clone(),
                session_id: "browser_lord_1".into(),
                observer: false,
                tx: lord_tx,
                reply: lord_snap_tx,
            })
            .unwrap();
        let _init_snap = lord_snap_rx.await.unwrap();

        let (obs_tx, mut obs_rx) = mpsc::unbounded_channel();
        let (obs_snap_tx, obs_snap_rx) = oneshot::channel();
        corp_auth
            .handle
            .send(RoomMsg::Subscribe {
                seat: corp_auth.seat.clone(),
                session_id: "cli_observer_corp".into(),
                observer: true,
                tx: obs_tx,
                reply: obs_snap_tx,
            })
            .unwrap();
        let _obs_snap = obs_snap_rx.await.unwrap();

        // Drain initial ClockState pushed on subscribe.
        let _ = tokio::time::timeout(Duration::from_millis(200), lord_rx.recv()).await;

        // 2. Verify copilot join policy: remote copilot without token MUST fail; loopback copilot succeeds!
        let remote_join = mgr.join_room_with_origin(
            JoinRoomReq {
                room_id: created.room_id.clone(),
                role: "lord".into(),
                token: None,
                player_name: Some("remote_attacker".into()),
                copilot: true,
            },
            false,
        );
        assert!(remote_join.is_err(), "non-loopback copilot attach without token must be rejected");

        let local_attach = mgr
            .join_room_with_origin(
                JoinRoomReq {
                    room_id: created.room_id.clone(),
                    role: "lord".into(),
                    token: None,
                    player_name: Some("local_agent_cli".into()),
                    copilot: true,
                },
                true,
            )
            .unwrap();
        assert_eq!(local_attach.token, created.lord_token);

        // Observer on Corp MUST NOT mark corp_connected = true!
        let snap_before = mgr.get_seat_snapshot(&created.room_id, &created.lord_token).unwrap();
        assert_eq!(snap_before["clock"]["lord_connected"], json!(true));
        assert_eq!(snap_before["clock"]["corp_connected"], json!(false));

        // 3. Submit a Lord fine-tariff command via HTTP sync endpoint -> browser WS MUST receive live Patch + 【CLI同步】!
        let cmd_resp = mgr
            .submit_cmd_sync(RoomCmdReq {
                room_id: created.room_id.clone(),
                token: local_attach.token.clone(),
                cmd: SeatCommand::SetCommodityTariffFine {
                    resource_id: "rare_gas".into(),
                    import_bp: 3000,
                    export_bp: 1000,
                    import_embargo: true,
                    export_embargo: false,
                },
                nonce: None,
                target_day: None,
            })
            .await
            .unwrap();
        assert!(cmd_resp.receipt.ok, "tariff cmd should succeed: {}", cmd_resp.receipt.message);

        // Verify Lord browser got live Patch containing 【CLI同步】 notice!
        let mut saw_lord_cli_patch = false;
        for _ in 0..4 {
            if let Ok(Some(msg)) = tokio::time::timeout(Duration::from_millis(300), lord_rx.recv()).await {
                if let ServerWsMsg::Patch { events, sections, .. } = msg {
                    if events.iter().any(|e| e.starts_with("【CLI同步】")) && sections.contains_key("fiscal") {
                        saw_lord_cli_patch = true;
                        break;
                    }
                }
            }
        }
        assert!(saw_lord_cli_patch, "connected Lord browser WS must immediately receive Patch with 【CLI同步】");

        // Verify Corp observer got its projected tariff/market diff WITHOUT leaking Lord's 【CLI同步】 notice!
        let mut saw_corp_patch = false;
        let mut leaked_lord_notice = false;
        for _ in 0..4 {
            if let Ok(Some(msg)) = tokio::time::timeout(Duration::from_millis(300), obs_rx.recv()).await {
                if let ServerWsMsg::Patch { events, .. } = msg {
                    if events.iter().any(|e| e.starts_with("【CLI同步】")) {
                        leaked_lord_notice = true;
                    }
                    saw_corp_patch = true;
                    break;
                }
            }
        }
        assert!(saw_corp_patch, "Corp observer must receive live Patch when Lord changes tariffs");
        assert!(!leaked_lord_notice, "Lord CLI sync notice must NEVER leak to Corp seat");

        // 4. Advance 5 days via HTTP sync endpoint -> Lord browser MUST receive day=5 update!
        let step_resp = mgr
            .step_days_sync(RoomStepReq {
                room_id: created.room_id.clone(),
                token: local_attach.token.clone(),
                days: 5,
                pause_first: true,
            })
            .await
            .unwrap();
        assert_eq!(step_resp.to_day, 5);
        let mut saw_day5 = false;
        for _ in 0..4 {
            if let Ok(Some(msg)) = tokio::time::timeout(Duration::from_millis(300), lord_rx.recv()).await {
                match msg {
                    ServerWsMsg::Patch { day, .. } | ServerWsMsg::Snapshot { day, .. } if day == 5 => {
                        saw_day5 = true;
                        break;
                    }
                    _ => {}
                }
            }
        }
        assert!(saw_day5, "connected browser WS must receive live day=5 update after CLI step");
        drop(mgr);
        let _ = std::fs::remove_file(&db_path);
    }

    #[test]
    fn slow_tempo_clock_speed_intervals_and_critical_keyframe_auto_slowdown() {
        // 1. Verify 1x = 1000ms (1s/day) slow-tempo baseline through 100x = 10ms across all 5 tiers.
        assert_eq!(MIN_SPEED, 1);
        assert_eq!(MAX_SPEED, 5);
        assert_eq!(speed_interval(1), Duration::from_millis(1_000));
        assert_eq!(speed_interval(2), Duration::from_millis(500));
        assert_eq!(speed_interval(3), Duration::from_millis(200));
        assert_eq!(speed_interval(4), Duration::from_millis(50));
        assert_eq!(speed_interval(5), Duration::from_millis(10));
        assert_eq!(speed_interval(99), Duration::from_millis(10));

        for tag in [
            "【海试揭晓】原型舰实测完成",
            "【封舱决策】主反应堆井即将封舱",
            "【跳帮警报】敌军陆战队破舱登舰",
            "【深空奇遇】探测到高能引力异常",
            "【宣战】已向敌国正式宣战！",
            "【资金断供】买方托管注资不足",
        ] {
            assert!(
                event_triggers_keyframe_slowdown(tag),
                "critical keyframe tag must trigger auto-slowdown: {tag}"
            );
        }
        assert!(!event_triggers_keyframe_slowdown("【月度事件】丰收季"));
        assert!(!event_triggers_keyframe_slowdown("200 名新兵结业转入皇家海军预备役"));

        // 2. Live RoomActor cruising at 100x (speed=5) automatically drops to 1x (speed=1) at day boundary
        // when a RollingMilestone stage transition emits 【资金断供】!
        let scripts_dir = test_scripts_dir();
        let spec = GalaxySpec {
            map_seed: "keyframe_slowdown_seed".into(),
            system_count: 24,
            empire_count: 2,
            use_static_test_map: false,
        };
        let (rules, weights) = load_v2_rules_helper(&scripts_dir).unwrap();
        let mut world = sc_core::v2::engine::new_world_v2(
            "room_keyframe".into(),
            &spec,
            "天枢帝国".into(),
            "星联造船".into(),
            false,
            false,
            rules,
        )
        .unwrap();

        let buyer_pid = world.player_polity_id.clone();
        let corp_id = world.player_corp_id.clone();
        let bp_id = world.corps[&corp_id]
            .blueprints
            .keys()
            .next()
            .unwrap()
            .clone();
        let bp_hull = world.corps[&corp_id].blueprints[&bp_id].hull_class;

        // Award a 2-stage RollingMilestone contract (Stage 0 = 400 Cr funded now; Stage 1 = 50,000 Cr > buyer balance!).
        let kf_dl = world.clock.day + 360;
        let ctr_id = sc_core::v2::contracts::award_rolling_milestone_contract(
            &mut world,
            &buyer_pid,
            &corp_id,
            &bp_id,
            bp_hull,
            kf_dl,
            &[
                (sc_core::milli::Milli::from_int(250), sc_core::milli::Milli::from_int(150)),
                (sc_core::milli::Milli::from_int(30_000), sc_core::milli::Milli::from_int(20_000)),
            ],
        )
        .unwrap();

        // Put an active RollingMilestone job 1 day away from finishing Stage 0 (`s_end = 50`).
        let hq_sys = world.corps[&corp_id].hq_system_id.clone();
        let frozen_bp = world.corps[&corp_id].blueprints[&bp_id].clone();
        let sched = world.contracts.procurements[&ctr_id].milestone_schedule.clone();
        let lot_id = world.contracts.procurements[&ctr_id].lots[0].lot_id.clone();
        world.corps.get_mut(&corp_id).unwrap().shipyard_jobs.push(
            sc_core::v2::types::ShipyardJobV2 {
                materials_prepaid: BTreeMap::new(),
                spot_replacement: false,
                materials_ordered: BTreeMap::new(),
                materials_due: BTreeMap::new(),
                procurement_channel: sc_core::v2::types::JitProcurementChannel::DomesticOnly,
                staging_deadline_day: 0,
                locked_unused_stock: BTreeMap::new(),
                failed_suppliers: BTreeMap::new(),
                id: "sjob_kf_1".into(),
                blueprint_id: bp_id,
                contract_id: Some(ctr_id),
                lot_id: Some(lot_id),
                house_deal_id: None,
                deployment_mode: "contract".into(),
                yard_scale: Some(bp_hull.yard_scale()),
                hull_custom_name: None,
                keel_laid_day: world.clock.day,
                frozen_origin: None,
                is_prototype_trial: false,
                l2_parts_prestocked: 0,
                total_labor: 100,
                completed_labor: 49,
                stage_index: 1,
                bom_cost_paid: sc_core::milli::Milli::from_int(200),
                system_id: hq_sys,
                frozen_blueprint: Some(frozen_bp),
                settlement_mode: sc_core::v2::types::SettlementMode::RollingMilestone,
                milestone_schedule: sched,
                spec_revision: 0,
                law_epoch: 0,
            },
        );

        let lord_seat = Seat::Lord {
            polity_id: buyer_pid,
        };
        let corp_seat = Seat::Corp { corp_id };
        let (init_lord, init_corp) = project_both_seats(&world, &lord_seat, &corp_seat);
        let (lv, lh) = serialize_view_and_hash(&init_lord);
        let (cv, ch) = serialize_view_and_hash(&init_corp);
        let mut clock_ctrl = ClockController::new(ClockMode::CoopFlexible);
        clock_ctrl.on_seat_connected(true);
        clock_ctrl.on_seat_connected(false);
        clock_ctrl.set_vote(true, false, 5);
        clock_ctrl.set_vote(false, false, 5);
        assert_eq!(clock_ctrl.effective(false, false, false, false), (false, 5));

        let init_clock = clock_ctrl.snapshot(false, false, None, false);
        let shared = Arc::new(RwLock::new(RoomSharedSnapshot {
            preview_bundle: (world.data_arc(), world.runtime_luts.clone().expect("bound preview")),
            lua_revision: world.rules_cfg.lua_revision,
            day: 0,
            date: world.clock.format_date(),
            month_index: 0,
            lord_rev: 1,
            corp_rev: 1,
            lord_view: lv,
            lord_hash: lh,
            corp_view: cv,
            corp_hash: ch,
            corp_state_for_preview: None,
            clock: init_clock,
            game_over_reason: None,
        }));
        let store = V2Store::open_in_memory().unwrap();
        let mut actor = RoomActor::new(
            "room_keyframe".into(),
            "Keyframe Slowdown Test".into(),
            scripts_dir,
            world,
            store,
            weights,
            clock_ctrl,
            lord_seat,
            corp_seat,
            init_lord,
            init_corp,
            shared,
        );

        let mut l_ev = Vec::new();
        let mut c_ev = Vec::new();
        actor.step_one_day_core(&mut l_ev, &mut c_ev).unwrap();
        assert!(
            c_ev.iter().any(|e| e.contains("【资金断供】")),
            "expected 【资金断供】 keyframe event on unfunded stage transition: {c_ev:?}"
        );
        let payload = actor.clock_payload();
        assert_eq!(payload.lord_want_speed, 1);
        assert_eq!(payload.corp_want_speed, 1);
        assert_eq!(payload.effective_speed, 1);
    }

    fn copy_dir_recursive_for_test(src: &Path, dst: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dst)?;
        for entry in std::fs::read_dir(src)? {
            let entry = entry?;
            let ty = entry.file_type()?;
            let to = dst.join(entry.file_name());
            if ty.is_dir() {
                copy_dir_recursive_for_test(&entry.path(), &to)?;
            } else {
                std::fs::copy(entry.path(), to)?;
            }
        }
        Ok(())
    }

    /// P3 Closure Gate (`06_final_design.md §3.3` & §7):
    /// 100 alternating valid + fault-injected hot reloads against a live `RoomManager`,
    /// verifying:
    /// 1. 40 valid JSON/Lua hot reloads atomically advance `lua_revision` & `script_epoch`,
    ///    recording content-addressed `v2_bundle_blobs` + `v2_room_epochs` in SQLite;
    /// 2. 60 fault injections across all 5 failure classes (float JSON, structural
    ///    `dense_id_tables` shift, sandbox escape / float Lua bytecode / syntax error,
    ///    infinite-loop gas exhaustion, and 0-Tick smoke runtime error) are rejected BEFORE
    ///    touching the live VM or `rules_cache`;
    /// 3. `cosmos_genesis_id` never mutates across all 100 iterations and SFC stays exact;
    /// 4. Restarting `RoomManager` against unmodified base disk files restores the exact
    ///    archived bundle blob from SQLite and replays forward bit-for-bit deterministically!
    #[tokio::test]
    async fn p3_100_iter_alternating_hot_reload_and_fault_injection_epoch_replay() {
        let tag = generate_secret_hex(8);
        let tmp_ws = std::env::temp_dir().join(format!("sc_p3_hotreload_ws_{tag}"));
        let tmp_db = std::env::temp_dir().join(format!("sc_p3_hotreload_{tag}.sqlite"));

        let repo_scripts = test_scripts_dir();
        let repo_root = repo_scripts.parent().unwrap();
        copy_dir_recursive_for_test(&repo_root.join("data").join("v2"), &tmp_ws.join("data").join("v2"))
            .expect("copy data/v2");
        copy_dir_recursive_for_test(
            &repo_root.join("scripts").join("v2"),
            &tmp_ws.join("scripts").join("v2"),
        )
        .expect("copy scripts/v2");

        let ws_scripts = tmp_ws.join("scripts");
        let rules_path = tmp_ws.join("data/v2/rules/core_rules.json");
        let units_path = tmp_ws.join("data/v2/units/ground_units.json");
        let peacetime_lua_path = tmp_ws.join("scripts/v2/economy/peacetime_policy.lua");

        let clean_rules = std::fs::read_to_string(&rules_path).unwrap();
        let clean_units = std::fs::read_to_string(&units_path).unwrap();
        let clean_peacetime = std::fs::read_to_string(&peacetime_lua_path).unwrap();

        let (room_id, lord_token, corp_token, initial_genesis_id, pre_day, pre_lord_hash, pre_corp_hash, final_rev) = {
            let mgr = RoomManager::new(tmp_db.clone(), ws_scripts.clone());
            let created = mgr
                .create_room(CreateRoomReq {
                    name: "P3百轮热重载容错压测房".into(),
                    map_seed: Some("p3_hotreload_seed_100".into()),
                    system_count: 24,
                    empire_count: 2,
                    use_static_test_map: false,
                    lord_name: "天枢热载帝国".into(),
                    corp_name: "星工热载巨企".into(),
                    lord_is_ai: true,
                    corp_is_ai: true,
                    lord_tutorial: false,
                    clock_mode: ClockMode::CoopFlexible,
                })
                .expect("create room");

            let store_probe = V2Store::open(&tmp_db).unwrap();
            let init_world = store_probe
                .load_live_state(&created.room_id)
                .unwrap()
                .expect("initial live state persisted");
            let init_genesis = init_world.cosmos_genesis_id.clone();
            drop(store_probe);

            let mut expected_rev = mgr.lua_revision();
            let mut valid_reloads = 0u32;
            let mut rejected_faults = 0u32;
            let mut active_rules_json = clean_rules.clone();
            let mut active_peacetime_lua = clean_peacetime.clone();

            for iter in 0u32..100 {
                match iter % 5 {
                    0 => {
                        // Valid JSON integer tweak (20 iterations).
                        let new_cap = 120 + (iter % 11) + 1;
                        let mutated = clean_rules.replace(
                            "\"merchant_capacity\": 120",
                            &format!("\"merchant_capacity\": {new_cap}"),
                        );
                        assert_ne!(mutated, clean_rules);
                        std::fs::write(&rules_path, &mutated).unwrap();
                        let rev = mgr
                            .reload_lua_all()
                            .unwrap_or_else(|e| panic!("iter {iter} valid JSON reload failed: {e}"));
                        expected_rev += 1;
                        assert_eq!(rev, expected_rev);
                        active_rules_json = mutated;
                        valid_reloads += 1;
                    }
                    1 => {
                        // Valid pure-integer Lua hot reload (20 iterations).
                        let mutated_lua = format!(
                            "{clean_peacetime}\n-- deterministic_reload_marker_iter_{iter}\n"
                        );
                        std::fs::write(&peacetime_lua_path, &mutated_lua).unwrap();
                        let rev = mgr
                            .reload_lua_all()
                            .unwrap_or_else(|e| panic!("iter {iter} valid Lua reload failed: {e}"));
                        expected_rev += 1;
                        assert_eq!(rev, expected_rev);
                        active_peacetime_lua = mutated_lua;
                        valid_reloads += 1;
                    }
                    2 => {
                        // Fault class A/B: float JSON literal OR illegal structural `dense_id_tables` shift (20 iterations).
                        if (iter / 5) % 2 == 0 {
                            let bad_json = clean_rules.replace(
                                "\"merchant_capacity\": 120",
                                "\"merchant_capacity\": 120.5",
                            );
                            std::fs::write(&rules_path, bad_json).unwrap();
                            let err = mgr.reload_lua_all().expect_err("float JSON must be rejected");
                            assert!(!err.is_empty());
                            std::fs::write(&rules_path, &active_rules_json).unwrap();
                        } else {
                            let bad_units = clean_units.replace(
                                "\"line_infantry\": {",
                                "\"hot_illegal_new_unit\": {\"id\":\"hot_illegal_new_unit\",\"label_zh\":\"非法热插编队\",\"faction_tag\":\"human\",\"is_human_recruitable\":true,\"attack_per_100\":12,\"defense_per_100\":12,\"control_per_100\":8,\"frontage_per_100\":1,\"train_days\":30,\"recruit_cost_mcr\":20000,\"monthly_upkeep_mcr_per_100\":200,\"vacuum_sealed\":false,\"entropy_immune\":false,\"inflicts_entropy_dread\":false,\"corridor_deployable\":true,\"batch_bom\":{\"alloys\":1},\"theater_adaptability_bp\":{\"ship_corridor_zero_g\":10000,\"urban_metropolis\":10000,\"open_plains_arid\":10000,\"extreme_cold\":10000,\"extreme_heat_volcanic\":10000,\"subterranean_cavern\":10000},\"counter_rules\":[],\"role_summary_zh\":\"热插非法测试\"},\n  \"line_infantry\": {",
                            );
                            assert_ne!(bad_units, clean_units);
                            std::fs::write(&units_path, bad_units).unwrap();
                            let err = mgr
                                .reload_lua_all()
                                .expect_err("structural dense_id_tables shift must be rejected live");
                            assert!(
                                err.contains("dense_id_tables") || err.contains("hot-reload"),
                                "expected structural dense_id_tables rejection error, got: {err}"
                            );
                            std::fs::write(&units_path, &clean_units).unwrap();
                        }
                        assert_eq!(mgr.lua_revision(), expected_rev, "failed reload must not bump revision");
                        rejected_faults += 1;
                    }
                    3 => {
                        // Fault class C: banned sandbox call / float literal bytecode gate / syntax error (20 iterations).
                        let bad_lua = match (iter / 5) % 3 {
                            0 => format!("{active_peacetime_lua}\nlocal _hack = os.execute('echo bad')\n"),
                            1 => format!("{active_peacetime_lua}\nlocal _bad_float = 1.25\n"),
                            _ => "function M.recommend_preset( ( broken_syntax".to_string(),
                        };
                        std::fs::write(&peacetime_lua_path, bad_lua).unwrap();
                        let err = mgr.reload_lua_all().expect_err("malicious/float/syntax Lua must be rejected");
                        assert!(!err.is_empty());
                        std::fs::write(&peacetime_lua_path, &active_peacetime_lua).unwrap();
                        assert_eq!(mgr.lua_revision(), expected_rev);
                        rejected_faults += 1;
                    }
                    _ => {
                        // Fault class D: 0-Tick smoke runtime error OR infinite-loop gas exhaustion (20 iterations).
                        let bad_lua = if (iter / 5) % 2 == 0 {
                            "local M = {}\nfunction M.recommend_preset(ctx)\n  while true do end\nend\nreturn M\n".to_string()
                        } else {
                            "local M = {}\nfunction M.recommend_preset(ctx)\n  error('injected_smoke_fault')\nend\nreturn M\n".to_string()
                        };
                        std::fs::write(&peacetime_lua_path, bad_lua).unwrap();
                        let err = mgr.reload_lua_all().expect_err("infinite loop / smoke error must be rejected");
                        assert!(!err.is_empty());
                        std::fs::write(&peacetime_lua_path, &active_peacetime_lua).unwrap();
                        assert_eq!(mgr.lua_revision(), expected_rev);
                        rejected_faults += 1;
                    }
                }

                // Periodic FIFO barrier + live simulation stepping (confirms live VM survived every fault!).
                if iter % 10 == 9 {
                    let step = mgr
                        .step_days_sync(RoomStepReq {
                            room_id: created.room_id.clone(),
                            token: created.lord_token.clone(),
                            days: 2,
                            pause_first: true,
                        })
                        .await
                        .unwrap_or_else(|e| panic!("room live step failed after iter {iter}: {e}"));
                    assert!(step.ok);
                }
            }

            assert_eq!(valid_reloads, 40);
            assert_eq!(rejected_faults, 60);

            // Final FIFO barrier ensuring all 40 valid UpdateRules epochs have been applied & persisted.
            let final_step = mgr
                .step_days_sync(RoomStepReq {
                    room_id: created.room_id.clone(),
                    token: created.lord_token.clone(),
                    days: 1,
                    pause_first: true,
                })
                .await
                .expect("final sync step");
            let pre_lord = mgr
                .get_seat_snapshot(&created.room_id, &created.lord_token)
                .unwrap();
            let pre_corp = mgr
                .get_seat_snapshot(&created.room_id, &created.corp_token)
                .unwrap();
            let pre_day = final_step.to_day;
            let pre_lh = pre_lord["view_hash"].as_str().unwrap().to_string();
            let pre_ch = pre_corp["view_hash"].as_str().unwrap().to_string();
            let final_rev = mgr.lua_revision();

            drop(mgr);
            std::thread::sleep(Duration::from_millis(60));
            (
                created.room_id,
                created.lord_token,
                created.corp_token,
                init_genesis,
                pre_day,
                pre_lh,
                pre_ch,
                final_rev,
            )
        };

        assert_eq!(final_rev, 41, "1 initial + 40 valid hot reloads = revision 41");

        // Audit SQLite epochs & deduplicated bundle archive blobs directly!
        let (archived_world, archived_data) = {
            let store = V2Store::open(&tmp_db).unwrap();
            let epochs = store.list_room_epochs(&room_id).unwrap();
            assert_eq!(
                epochs.len(),
                41,
                "expected 41 recorded epochs (initial + 40 valid reloads), got {}",
                epochs.len()
            );
            for (seq, _day, bhash) in &epochs {
                let blob = store
                    .load_bundle_blob(bhash)
                    .unwrap()
                    .unwrap_or_else(|| panic!("missing v2_bundle_blobs entry for epoch {seq} hash {bhash}"));
                let reconstructed = CompiledV2Data::from_archive_blob(&blob)
                    .unwrap_or_else(|e| panic!("failed to reconstruct archived bundle at epoch {seq}: {e}"));
                assert_eq!(reconstructed.bundle_hash, *bhash);
            }
            let live = store
                .load_live_state(&room_id)
                .unwrap()
                .expect("live state persisted");
            live.ledger.verify_invariants().expect("SFC invariant intact after 100 reload iterations");
            assert_eq!(
                live.cosmos_genesis_id, initial_genesis_id,
                "hot reloads must NEVER mutate immutable cosmos_genesis_id"
            );
            assert_eq!(live.script_epoch, 41);
            assert_eq!(live.clock.day, pre_day);
            let final_blob = store
                .load_bundle_blob(&live.bundle_hash)
                .unwrap()
                .expect("final live bundle archived in SQLite");
            let final_data = CompiledV2Data::from_archive_blob(&final_blob).unwrap();
            (live, final_data)
        };

        // Restart RoomManager pointing at UNMODIFIED repo `scripts/` -> MUST restore exact archived bundle & hashes!
        {
            let mgr2 = RoomManager::new(tmp_db.clone(), repo_scripts);
            let post_lord = mgr2.get_seat_snapshot(&room_id, &lord_token).unwrap();
            let post_corp = mgr2.get_seat_snapshot(&room_id, &corp_token).unwrap();
            assert_eq!(post_lord["day"].as_u64(), Some(pre_day));
            assert_eq!(post_lord["view_hash"].as_str(), Some(pre_lord_hash.as_str()));
            assert_eq!(post_corp["view_hash"].as_str(), Some(pre_corp_hash.as_str()));
            drop(mgr2);
            std::thread::sleep(Duration::from_millis(40));
        }

        // Bit-exact epoch replay check: two independent replays from the restored live state + archived SQLite bundle
        // stepping 35 days across a full month boundary MUST produce identical WorldV2 state!
        let weights = V2AiWeights::from_data(&archived_data.ai_weights);
        let mut replay_a = archived_world.clone();
        let mut replay_b = archived_world;
        let mut host_a = V2LuaPolicyHost::compile_and_bake(archived_data.clone()).unwrap();
        let mut host_b = V2LuaPolicyHost::compile_and_bake(archived_data).unwrap();
        replay_a.bind_runtime(host_a.data(), host_a.luts());
        replay_b.bind_runtime(host_b.data(), host_b.luts());
        for _ in 0..35 {
            step_day_v2_with_host(&mut replay_a, &weights, &mut host_a, None).unwrap();
            step_day_v2_with_host(&mut replay_b, &weights, &mut host_b, None).unwrap();
        }
        replay_a.ledger.verify_invariants().unwrap();
        replay_b.ledger.verify_invariants().unwrap();
        let bytes_a = serde_json::to_string(&replay_a).unwrap();
        let bytes_b = serde_json::to_string(&replay_b).unwrap();
        assert_eq!(
            bytes_a, bytes_b,
            "archived epoch replay across month boundary must be bit-for-bit identical"
        );

        let _ = std::fs::remove_dir_all(&tmp_ws);
        let _ = std::fs::remove_file(&tmp_db);
        let _ = std::fs::remove_file(format!("{}-wal", tmp_db.display()));
        let _ = std::fs::remove_file(format!("{}-shm", tmp_db.display()));
    }

    #[tokio::test]
    async fn multi_room_barrier_2pc_purges_rejected_sqlite_epoch_and_preserves_monotonic_epochs() {
        let tag = generate_secret_hex(8);
        let tmp_ws = std::env::temp_dir().join(format!("sc_2pc_hotreload_ws_{tag}"));
        let tmp_db = std::env::temp_dir().join(format!("sc_2pc_hotreload_{tag}.sqlite"));

        let repo_scripts = test_scripts_dir();
        let repo_root = repo_scripts.parent().unwrap();
        copy_dir_recursive_for_test(
            &repo_root.join("data").join("v2"),
            &tmp_ws.join("data").join("v2"),
        )
        .expect("copy data/v2");
        copy_dir_recursive_for_test(
            &repo_root.join("scripts").join("v2"),
            &tmp_ws.join("scripts").join("v2"),
        )
        .expect("copy scripts/v2");

        let ws_scripts = tmp_ws.join("scripts");
        let rules_path = tmp_ws.join("data/v2/rules/core_rules.json");
        let cosmos_eval_path = tmp_ws.join("scripts/v2/cosmos/eval.lua");
        let clean_rules = std::fs::read_to_string(&rules_path).unwrap();
        let clean_eval = std::fs::read_to_string(&cosmos_eval_path).unwrap();

        let mgr = RoomManager::new(tmp_db.clone(), ws_scripts);
        let r1 = mgr
            .create_room(CreateRoomReq {
                name: "2PC房间A".into(),
                map_seed: Some("2pc_room_a".into()),
                system_count: 24,
                empire_count: 2,
                use_static_test_map: false,
                lord_name: "皇室A".into(),
                corp_name: "巨企A".into(),
                lord_is_ai: true,
                corp_is_ai: true,
                lord_tutorial: false,
                clock_mode: ClockMode::CoopFlexible,
            })
            .expect("create room A");
        let r2 = mgr
            .create_room(CreateRoomReq {
                name: "2PC房间B".into(),
                map_seed: Some("2pc_room_b".into()),
                system_count: 24,
                empire_count: 2,
                use_static_test_map: false,
                lord_name: "皇室B".into(),
                corp_name: "巨企B".into(),
                lord_is_ai: true,
                corp_is_ai: true,
                lord_tutorial: false,
                clock_mode: ClockMode::CoopFlexible,
            })
            .expect("create room B");

        // Determine lexicographically later room so the earlier room COMPLETES Phase-1 SQLite write
        // before the later room hits the injected SQLite failure!
        let (first_room, second_room) = if r1.room_id < r2.room_id {
            (&r1, &r2)
        } else {
            (&r2, &r1)
        };

        // 1. Valid hot-reload #1 -> advances both rooms cleanly to rev 2 / script_epoch 2.
        let mut doc1: Value = serde_json::from_str(&clean_rules).unwrap();
        doc1["procurement_horizon_days"] = json!(365);
        std::fs::write(&rules_path, serde_json::to_string_pretty(&doc1).unwrap()).unwrap();
        let rev2 = mgr.reload_lua_all().expect("first valid reload");
        assert_eq!(rev2, 2);

        let pre_law_epoch = {
            let store = V2Store::open(&tmp_db).unwrap();
            let w_first = store.load_live_state(&first_room.room_id).unwrap().unwrap();
            assert_eq!(w_first.script_epoch, 2);
            assert_eq!(store.list_room_epochs(&first_room.room_id).unwrap().len(), 2);
            w_first.law_epoch
        };

        // 2. Inject a SQLite trigger rejecting epoch 3 ONLY on `second_room`, AND mutate BOTH
        // `core_rules.json` AND `cosmos/eval.lua` (which would increment `law_epoch` if not rolled back!).
        {
            let store = V2Store::open(&tmp_db).unwrap();
            store
                .exec_raw_sql_for_test(&format!(
                    "CREATE TRIGGER fail_second_room_epoch3
                     BEFORE INSERT ON v2_room_epochs
                     WHEN NEW.room_id = '{}' AND NEW.epoch_seq = 3
                     BEGIN
                         SELECT RAISE(ABORT, 'injected_second_room_sqlite_fault');
                     END;",
                    second_room.room_id
                ))
                .unwrap();
        }
        doc1["procurement_horizon_days"] = json!(370);
        std::fs::write(&rules_path, serde_json::to_string_pretty(&doc1).unwrap()).unwrap();
        std::fs::write(&cosmos_eval_path, format!("{clean_eval}\n-- epoch3_rejected_comment\n"))
            .unwrap();
        let rejected_bundle_hash = CompiledV2Data::load_from_dirs(
            &tmp_ws.join("data/v2"),
            &tmp_ws.join("scripts/v2"),
            &[],
        )
        .unwrap()
        .bundle_hash
        .clone();

        let err = mgr
            .reload_lua_all()
            .expect_err("reload must fail when second room fails Phase-1 persistence");
        assert!(
            err.contains("injected_second_room_sqlite_fault"),
            "unexpected error: {err}"
        );
        assert_eq!(mgr.lua_revision(), 2);

        // Verify `first_room` NEVER exposed rev 3, NEVER incremented `script_epoch` or `law_epoch`,
        // and purged epoch 3 + unreferenced `rejected_bundle_hash` from SQLite!
        let snap_first = mgr
            .get_seat_snapshot(&first_room.room_id, &first_room.lord_token)
            .unwrap();
        assert_eq!(snap_first["lua_revision"].as_u64(), Some(2));
        {
            let store = V2Store::open(&tmp_db).unwrap();
            let epochs_first = store.list_room_epochs(&first_room.room_id).unwrap();
            let epochs_second = store.list_room_epochs(&second_room.room_id).unwrap();
            assert_eq!(
                epochs_first.iter().map(|e| e.0).collect::<Vec<_>>(),
                vec![1, 2],
                "rejected epoch 3 must be purged from first_room SQLite v2_room_epochs"
            );
            assert_eq!(
                epochs_second.iter().map(|e| e.0).collect::<Vec<_>>(),
                vec![1, 2],
            );
            assert!(
                store.load_bundle_blob(&rejected_bundle_hash).unwrap().is_none(),
                "unreferenced rejected bundle blob must be purged from v2_bundle_blobs"
            );
            let w_first = store.load_live_state(&first_room.room_id).unwrap().unwrap();
            assert_eq!(w_first.script_epoch, 2, "script_epoch must not double-increment");
            assert_eq!(w_first.law_epoch, pre_law_epoch, "law_epoch must not increment on aborted reload");
            assert_eq!(w_first.rules_cfg.lua_revision, 2);

            store
                .exec_raw_sql_for_test("DROP TRIGGER fail_second_room_epoch3;")
                .unwrap();
        }

        // 3. Subsequent valid reload succeeds cleanly at epoch 3 (zero gap in epoch_seq!).
        std::fs::write(&cosmos_eval_path, &clean_eval).unwrap();
        doc1["procurement_horizon_days"] = json!(375);
        std::fs::write(&rules_path, serde_json::to_string_pretty(&doc1).unwrap()).unwrap();
        let rev3 = mgr.reload_lua_all().expect("subsequent valid reload");
        assert_eq!(rev3, 3);
        {
            let store = V2Store::open(&tmp_db).unwrap();
            assert_eq!(
                store
                    .list_room_epochs(&first_room.room_id)
                    .unwrap()
                    .iter()
                    .map(|e| e.0)
                    .collect::<Vec<_>>(),
                vec![1, 2, 3]
            );
            assert_eq!(
                store
                    .list_room_epochs(&second_room.room_id)
                    .unwrap()
                    .iter()
                    .map(|e| e.0)
                    .collect::<Vec<_>>(),
                vec![1, 2, 3]
            );
        }

        // 4. Snapshot-rewind history preservation (`M2`): rewind `first_room` back to its initial
        // verified snapshot (`script_epoch == 1`) while `v2_room_epochs` holds accepted `[1, 2, 3]`,
        // then trigger an aborted reload (`first_room` stages over `epoch_seq = 2` while `second_room`
        // fails on `epoch_seq = 4`), and assert `first_room`'s accepted `[1, 2, 3]` history
        // (including `effective_day` & `bundle_hash`) is preserved byte-for-byte!
        let accepted_history_before = {
            let store = V2Store::open(&tmp_db).unwrap();
            store.list_room_epochs(&first_room.room_id).unwrap()
        };
        assert_eq!(accepted_history_before.len(), 3);
        mgr.get_room_handle(&first_room.room_id)
            .unwrap()
            .send(RoomMsg::RollbackLastVerified {
                reason: "test_rewind_to_epoch1".into(),
            })
            .expect("send rollback to last verified");
        // Sync barrier on `first_room` to ensure `RollbackLastVerified` finished before next reload.
        let _ = mgr
            .step_days_sync(RoomStepReq {
                room_id: first_room.room_id.clone(),
                token: first_room.lord_token.clone(),
                days: 1,
                pause_first: true,
            })
            .await
            .expect("step after rollback");
        {
            let store = V2Store::open(&tmp_db).unwrap();
            let rewound = store.load_live_state(&first_room.room_id).unwrap().unwrap();
            assert_eq!(rewound.script_epoch, 1);
            store
                .exec_raw_sql_for_test(&format!(
                    "CREATE TRIGGER fail_second_room_epoch4
                     BEFORE INSERT ON v2_room_epochs
                     WHEN NEW.room_id = '{}' AND NEW.epoch_seq = 4
                     BEGIN
                         SELECT RAISE(ABORT, 'injected_second_room_epoch4_fault');
                     END;",
                    second_room.room_id
                ))
                .unwrap();
        }
        doc1["procurement_horizon_days"] = json!(380);
        std::fs::write(&rules_path, serde_json::to_string_pretty(&doc1).unwrap()).unwrap();
        let err4 = mgr
            .reload_lua_all()
            .expect_err("reload after rewind must abort when second_room fails epoch 4");
        assert!(err4.contains("injected_second_room_epoch4_fault"));
        {
            let store = V2Store::open(&tmp_db).unwrap();
            let accepted_history_after = store.list_room_epochs(&first_room.room_id).unwrap();
            assert_eq!(
                accepted_history_after, accepted_history_before,
                "aborted reload after snapshot rewind must preserve ALL previously accepted epochs [1, 2, 3] and their effective_day/bundle_hash verbatim!"
            );
        }

        drop(mgr);
        std::thread::sleep(Duration::from_millis(40));
        let _ = std::fs::remove_dir_all(&tmp_ws);
        let _ = std::fs::remove_file(&tmp_db);
        let _ = std::fs::remove_file(format!("{}-wal", tmp_db.display()));
        let _ = std::fs::remove_file(format!("{}-shm", tmp_db.display()));
    }
}
