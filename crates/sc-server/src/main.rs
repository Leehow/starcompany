//! Web HTTP + WebSocket server hosting the native `web/` frontend:
//! - Classic single-player RPC (`sc-app`)
//! - V2 Asymmetric Two-Player Multiplayer Authoritative Room Server (`/api/room.*` + `/ws/rooms/{room_id}`)

mod room;
mod ws;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::{ConnectInfo, FromRequestParts, Path, State};
use axum::http::request::Parts;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use clap::Parser;
use sc_app::{AppConfig, AppService};
use serde::Deserialize;
use serde_json::{json, Value};
use tower_http::services::ServeDir;

use crate::room::{
    CreateRoomReq, JoinRoomReq, RoomClockReq, RoomCmdReq, RoomManager, RoomStepReq, RoomToggleAiReq,
};
use crate::ws::OriginPolicy;

#[derive(Clone)]
pub struct ServerState {
    pub app: Arc<AppService>,
    pub rooms: Arc<RoomManager>,
    pub origin_policy: Arc<OriginPolicy>,
}

#[derive(Debug, Parser)]
#[command(name = "sc-server", about = "StarCompany Web 控制台与双人联机权威服务器")]
struct Cli {
    #[arg(long, default_value = "127.0.0.1")]
    host: String,
    #[arg(long, default_value_t = 8765)]
    port: u16,
    #[arg(long, default_value = ".")]
    root: PathBuf,
    #[arg(long)]
    db: Option<PathBuf>,
    /// 允许局域网私网 IP (192.168.*/10.*/172.16-31.*/100.64-127.*) 与 *.local 来源的 WebSocket 联机；
    /// 当 --host 绑定非回环地址（如 0.0.0.0）时自动开启。
    #[arg(long, default_value_t = false)]
    allow_lan_origins: bool,
    /// 额外信任的 WebSocket Origin 白名单（可重复传入，例如 --allow-origin https://game.example.com）
    #[arg(long = "allow-origin")]
    allow_origins: Vec<String>,
}

async fn health(State(st): State<ServerState>) -> impl IntoResponse {
    Json(json!({
        "ok": true,
        "app": "StarCompany",
        "v2_multiplayer": true,
        "cpu_threads": rayon::current_num_threads(),
        "lua_v2_revision": st.rooms.lua_revision(),
    }))
}

#[derive(Debug, Deserialize)]
struct TokenRoomArg {
    room_id: String,
    token: String,
}

async fn room_create(
    State(st): State<ServerState>,
    Json(req): Json<CreateRoomReq>,
) -> Response {
    match st.rooms.create_room(req) {
        Ok(resp) => (StatusCode::OK, Json(json!(resp))).into_response(),
        Err(msg) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": { "code": "room_create_failed", "message": msg } })),
        )
            .into_response(),
    }
}

struct MaybePeerAddr(Option<SocketAddr>);

impl<S: Send + Sync> FromRequestParts<S> for MaybePeerAddr {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let addr = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|ConnectInfo(a)| *a);
        Ok(Self(addr))
    }
}

async fn room_join(
    State(st): State<ServerState>,
    MaybePeerAddr(peer): MaybePeerAddr,
    Json(req): Json<JoinRoomReq>,
) -> Response {
    let is_loopback = peer.is_some_and(|addr| addr.ip().is_loopback());
    match st.rooms.join_room_with_origin(req, is_loopback) {
        Ok(resp) => (StatusCode::OK, Json(json!(resp))).into_response(),
        Err(msg) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": { "code": "room_join_failed", "message": msg } })),
        )
            .into_response(),
    }
}

async fn room_cmd(State(st): State<ServerState>, Json(req): Json<RoomCmdReq>) -> Response {
    match st.rooms.submit_cmd_sync(req).await {
        Ok(resp) => (StatusCode::OK, Json(json!(resp))).into_response(),
        Err(msg) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": { "code": "room_cmd_failed", "message": msg } })),
        )
            .into_response(),
    }
}

async fn room_step(State(st): State<ServerState>, Json(req): Json<RoomStepReq>) -> Response {
    match st.rooms.step_days_sync(req).await {
        Ok(resp) => (StatusCode::OK, Json(json!(resp))).into_response(),
        Err(msg) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": { "code": "room_step_failed", "message": msg } })),
        )
            .into_response(),
    }
}

async fn room_clock(State(st): State<ServerState>, Json(req): Json<RoomClockReq>) -> Response {
    match st.rooms.clock_vote_sync(req).await {
        Ok(clock) => (StatusCode::OK, Json(json!({ "ok": true, "clock": clock }))).into_response(),
        Err(msg) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": { "code": "room_clock_failed", "message": msg } })),
        )
            .into_response(),
    }
}

async fn room_toggle_ai(
    State(st): State<ServerState>,
    Json(req): Json<RoomToggleAiReq>,
) -> Response {
    match st.rooms.toggle_ai_sync(req).await {
        Ok(clock) => (StatusCode::OK, Json(json!({ "ok": true, "clock": clock }))).into_response(),
        Err(msg) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": { "code": "room_toggle_ai_failed", "message": msg } })),
        )
            .into_response(),
    }
}

/// Self-describing unified V2 command schema shared by Web UI and headless `sc-cli`.
async fn v2_schema() -> impl IntoResponse {
    Json(json!({
        "schema_version": sc_core::v2::types::V2_SCHEMA_VERSION,
        "endpoints": {
            "health": "GET /api/health",
            "schema": "GET /api/v2/schema",
            "catalog": "GET /api/v2/catalog",
            "room_list": "POST /api/room.list",
            "room_create": "POST /api/room.create",
            "room_join": "POST /api/room.join",
            "room_snapshot": "POST /api/room.snapshot",
            "room_cmd": "POST /api/room.cmd",
            "room_step": "POST /api/room.step",
            "room_clock": "POST /api/room.clock",
            "room_toggle_ai": "POST /api/room.toggle_ai",
            "room_reload_lua": "POST /api/room.reload_lua",
            "room_rollback": "POST /api/room.rollback",
            "blueprint_preview": "POST /api/v2/blueprint.preview",
            "ship_layout_preview": "POST /api/v2/ship_layout.preview",
            "ship_deck_preview": "POST /api/v2/ship_deck.preview",
            "ship_refit_preview": "POST /api/v2/ship_refit.preview",
            "ws_stream": "GET /ws/rooms/{room_id}"
        },
        "commands": sc_core::v2::types::SeatCommand::schema_catalog(),
    }))
}

async fn v2_catalog(State(st): State<ServerState>) -> impl IntoResponse {
    Json(st.rooms.catalog_json())
}

async fn room_list(State(st): State<ServerState>) -> impl IntoResponse {
    let rooms = st.rooms.list_rooms();
    Json(json!({ "rooms": rooms }))
}

async fn room_snapshot(
    State(st): State<ServerState>,
    Json(arg): Json<TokenRoomArg>,
) -> Response {
    match st.rooms.get_seat_snapshot(&arg.room_id, &arg.token) {
        Ok(snap) => (StatusCode::OK, Json(snap)).into_response(),
        Err(msg) => (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": { "code": "forbidden", "message": msg } })),
        )
            .into_response(),
    }
}

async fn room_reload_lua(State(st): State<ServerState>) -> Response {
    match st.rooms.reload_lua_all() {
        Ok(rev) => (StatusCode::OK, Json(json!({ "reloaded": true, "lua_revision": rev }))).into_response(),
        Err(msg) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": { "code": "lua_reload_failed", "message": msg } })),
        )
            .into_response(),
    }
}

#[derive(Debug, Deserialize)]
struct BlueprintPreviewReq {
    #[serde(default)]
    room_id: Option<String>,
    #[serde(default)]
    token: Option<String>,
    hull_class: sc_core::v2::types::HullClass,
    #[serde(default = "default_preview_tier")]
    thruster_tier: u8,
    #[serde(default = "default_preview_tier")]
    armor_tier: u8,
    #[serde(default = "default_preview_tier")]
    weapon_tier: u8,
    #[serde(default)]
    automation_tier: u8,
    #[serde(default = "default_preview_proc")]
    process_id: String,
    #[serde(default)]
    slots: Option<Vec<sc_core::v2::types::BlueprintSlotInstallV2>>,
    #[serde(default)]
    auto_preset: Option<String>,
}

fn default_preview_tier() -> u8 {
    1
}

fn default_preview_proc() -> String {
    "proc_standard".to_string()
}

/// Authoritative Pure-Rust V2 Blueprint CAD Preview (`ZERO` math in frontend JS!).
/// Supports BOTH slot-topology custom component layouts (`slots: Some(...)` or `auto_preset`)
/// and legacy tier parameters.
async fn v2_blueprint_preview(
    State(st): State<ServerState>,
    Json(req): Json<BlueprintPreviewReq>,
) -> impl IntoResponse {
    let corp_state = match (req.room_id.as_deref(), req.token.as_deref()) {
        (Some(rid), Some(tok)) if !rid.is_empty() && !tok.is_empty() => {
            st.rooms.get_corp_preview_state(rid, tok)
        }
        _ => None,
    };

    let layout = sc_core::v2::corp_industry::hull_slot_layout(req.hull_class);
    let (used_slots, specs) = if let Some(preset) = req.auto_preset.as_deref() {
        let role = match preset {
            "heavy_armor" | "heavy_brawler" => "heavy_brawler",
            "high_auto" | "automated_expedition" => "automated_expedition",
            "stealth_raider" => "stealth_raider",
            "laser_hunter" => "laser_hunter",
            "mirror_escort" => "mirror_escort",
            "missile_barrage" => "missile_barrage",
            _ => "balanced",
        };
        let synth = sc_core::v2::corp_industry::synthesize_slots_for_role(
            corp_state.as_ref(),
            req.hull_class,
            role,
        );
        let s = sc_core::v2::corp_industry::evaluate_modular_blueprint_specs(
            corp_state.as_ref(),
            req.hull_class,
            &synth,
            &req.process_id,
        );
        (synth, s)
    } else if let Some(ref custom_slots) = req.slots {
        let s = sc_core::v2::corp_industry::evaluate_modular_blueprint_specs(
            corp_state.as_ref(),
            req.hull_class,
            custom_slots,
            &req.process_id,
        );
        (custom_slots.clone(), s)
    } else {
        let synth = sc_core::v2::corp_industry::synthesize_slots_for_hull(
            corp_state.as_ref(),
            req.hull_class,
            req.automation_tier.clamp(0, 3),
            req.armor_tier >= 2,
        );
        let s = sc_core::v2::military::compute_frozen_blueprint_specs(
            req.hull_class,
            req.thruster_tier.clamp(1, 3),
            req.armor_tier.clamp(1, 3),
            req.weapon_tier.clamp(1, 3),
            req.automation_tier.clamp(0, 3),
            &req.process_id,
        );
        (synth, s)
    };

    let mut out = serde_json::to_value(&specs).unwrap_or_else(|_| json!({}));
    if let Some(obj) = out.as_object_mut() {
        obj.insert("slots".to_string(), json!(used_slots));
        obj.insert("hull_layout".to_string(), json!(layout));
    }
    Json(out)
}

#[derive(Debug, Deserialize)]
struct ComponentPreviewReq {
    #[serde(default)]
    room_id: Option<String>,
    #[serde(default)]
    token: Option<String>,
    category: sc_core::v2::types::ComponentCategory,
    subtype: String,
    material_family: sc_core::v2::types::MaterialFamily,
    #[serde(default = "default_preview_proc")]
    process_id: String,
    intensity_bp: u16,
    tuning_bp: u16,
}

/// Authoritative Pure-Rust Component Prototype CAD Preview (`use_true == false` strictly enforced!).
async fn v2_component_preview(
    State(st): State<ServerState>,
    Json(req): Json<ComponentPreviewReq>,
) -> impl IntoResponse {
    let corp_state = match (req.room_id.as_deref(), req.token.as_deref()) {
        (Some(rid), Some(tok)) if !rid.is_empty() && !tok.is_empty() => {
            st.rooms.get_corp_preview_state(rid, tok)
        }
        _ => None,
    };
    let resp = sc_core::v2::corp_science::preview_component_design(
        corp_state.as_ref(),
        req.category,
        &req.subtype,
        req.material_family,
        &req.process_id,
        req.intensity_bp,
        req.tuning_bp,
    );
    Json(resp)
}

// --- [lego-ship-architect] ---
#[derive(Debug, Deserialize)]
struct ShipLayoutPreviewReq {
    #[serde(default)]
    room_id: Option<String>,
    #[serde(default)]
    token: Option<String>,
    #[serde(default)]
    layout: Option<sc_core::v2::ship_blocks::MacroBlockLayout>,
    #[serde(default)]
    chassis: Option<sc_core::v2::ship_blocks::BlockChassisTier>,
    #[serde(default)]
    preset: Option<String>,
    #[serde(default)]
    apply_fix_index: Option<usize>,
}

/// Authoritative Pure-Rust LEGO Macro-Block Layout & 4-Constraint Preview (`POST /api/v2/ship_layout.preview`).
async fn v2_ship_layout_preview(
    State(st): State<ServerState>,
    Json(req): Json<ShipLayoutPreviewReq>,
) -> impl IntoResponse {
    let corp_state = match (req.room_id.as_deref(), req.token.as_deref()) {
        (Some(rid), Some(tok)) if !rid.is_empty() && !tok.is_empty() => {
            st.rooms.get_corp_preview_state(rid, tok)
        }
        _ => None,
    };
    let target_chassis = req
        .chassis
        .or_else(|| req.layout.as_ref().map(|l| l.chassis))
        .unwrap_or(sc_core::v2::ship_blocks::BlockChassisTier::Capital);
    let base_layout = if let Some(preset) = req.preset.as_deref() {
        sc_core::v2::ship_blocks::synthesize_preset_layout(target_chassis, preset)
    } else if let Some(mut custom) = req.layout {
        if let Some(ch) = req.chassis {
            if custom.chassis != ch {
                custom = sc_core::v2::ship_blocks::synthesize_preset_layout(ch, "armed_merchantman");
            }
        }
        custom
    } else {
        sc_core::v2::ship_blocks::synthesize_preset_layout(target_chassis, "armed_merchantman")
    };
    let resp = sc_core::v2::ship_blocks::preview_ship_macro_layout(
        corp_state.as_ref(),
        base_layout,
        req.apply_fix_index,
    );
    Json(resp)
}

#[derive(Debug, Deserialize)]
struct ShipDeckPreviewReq {
    #[serde(default)]
    chassis: Option<sc_core::v2::ship_blocks::BlockChassisTier>,
    #[serde(default)]
    preset: Option<String>,
    #[serde(default)]
    deck_layout: Option<sc_core::v2::ship::DeckLayout>,
    #[serde(default)]
    apply_repair_index: Option<usize>,
}

/// Authoritative Pure-Rust 3D Multi-Deck Preview (`POST /api/v2/ship_deck.preview`):
/// Zero JS physics, gravity, armor, or coordinate math!
async fn v2_ship_deck_preview(Json(req): Json<ShipDeckPreviewReq>) -> impl IntoResponse {
    let target_chassis = req
        .chassis
        .or_else(|| req.deck_layout.as_ref().map(|l| l.chassis))
        .unwrap_or(sc_core::v2::ship_blocks::BlockChassisTier::Capital);
    let mut layout = if let Some(preset) = req.preset.as_deref() {
        sc_core::v2::ship::synthesize_multideck_preset(target_chassis, preset)
    } else if let Some(mut custom) = req.deck_layout {
        if let Some(ch) = req.chassis {
            if custom.chassis != ch {
                custom = sc_core::v2::ship::synthesize_multideck_preset(ch, "dreadnought");
            }
        }
        custom
    } else {
        sc_core::v2::ship::synthesize_multideck_preset(target_chassis, "dreadnought")
    };

    if let Some(fix_idx) = req.apply_repair_index {
        let plans = sc_core::v2::ship::suggest_deck_repairs(&layout);
        if let Some(chosen) = plans.get(fix_idx) {
            layout = chosen.patched_layout.clone();
        }
    }

    let geometry = sc_core::v2::ship::build_deck_geometry(layout.chassis);
    let evaluation = sc_core::v2::ship::evaluate_deck_layout(&layout);
    let repairs = if evaluation.valid {
        Vec::new()
    } else {
        sc_core::v2::ship::suggest_deck_repairs(&layout)
    };
    let catalog = sc_core::v2::ship::build_deck_module_catalog();

    Json(serde_json::json!({
        "ok": true,
        "geometry": geometry,
        "layout": layout,
        "evaluation": evaluation,
        "repairs": repairs,
        "catalog": catalog,
    }))
}

#[derive(Debug, Deserialize)]
struct ShipRefitPreviewReq {
    room_id: String,
    token: String,
    ship_id: String,
    #[serde(default)]
    cell_fitouts: Option<std::collections::BTreeMap<u8, sc_core::v2::ship_blocks::FitOutKind>>,
    #[serde(default)]
    preset_id: Option<String>,
}

/// Authoritative Pure-Rust In-Port Interior FitOut Refit Auto-Calculator (`POST /api/v2/ship_refit.preview`).
/// Authenticated for BOTH Lord and Corp seats (zero JS pricing or physics math!).
async fn v2_ship_refit_preview(
    State(st): State<ServerState>,
    Json(req): Json<ShipRefitPreviewReq>,
) -> Response {
    match st
        .rooms
        .preview_ship_interior_refit(
            &req.room_id,
            &req.token,
            req.ship_id,
            req.cell_fitouts,
            req.preset_id,
        )
        .await
    {
        Ok(resp) => Json(resp).into_response(),
        Err(msg) => (StatusCode::BAD_REQUEST, Json(json!({ "ok": false, "error_zh": msg }))).into_response(),
    }
}

#[derive(Debug, Deserialize)]
struct OrderQuoteReq {
    room_id: String,
    token: String,
    blueprint_id: String,
    #[serde(default)]
    contract_id: Option<String>,
    #[serde(default)]
    deployment_mode: Option<String>,
    #[serde(default)]
    channel: sc_core::v2::types::JitProcurementChannel,
}

/// Authoritative Pure-Rust Live JIT Ship Build Order Quote (`POST /api/v2/order.quote`, zero JS pricing!).
async fn v2_order_quote(
    State(st): State<ServerState>,
    Json(req): Json<OrderQuoteReq>,
) -> Response {
    match st
        .rooms
        .quote_ship_build_jit(
            &req.room_id,
            &req.token,
            req.blueprint_id,
            req.contract_id,
            req.deployment_mode,
            req.channel,
        )
        .await
    {
        Ok(quote) => (StatusCode::OK, Json(quote)).into_response(),
        Err(msg) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": { "code": "quote_failed", "message": msg } })),
        )
            .into_response(),
    }
}

async fn room_rollback(
    State(st): State<ServerState>,
    Json(arg): Json<TokenRoomArg>,
) -> Response {
    match st.rooms.rollback_room(&arg.room_id, &arg.token) {
        Ok(msg) => (StatusCode::OK, Json(json!({ "ok": true, "message": msg }))).into_response(),
        Err(msg) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": { "code": "rollback_failed", "message": msg } })),
        )
            .into_response(),
    }
}

async fn ws_room_route(
    path: Path<String>,
    headers: axum::http::HeaderMap,
    ws_up: axum::extract::ws::WebSocketUpgrade,
    State(st): State<ServerState>,
) -> Response {
    ws::ws_room_handler(path, headers, ws_up, st.rooms, st.origin_policy).await
}

/// Classic single-player RPC dispatcher (explicitly isolated from V2 rooms).
async fn rpc_dispatch(
    State(st): State<ServerState>,
    peer: MaybePeerAddr,
    Path(method): Path<String>,
    body: Option<Json<Value>>,
) -> Response {
    // Route V2 room methods cleanly even when called via `/api/room.*`
    let params = body.map(|Json(v)| v).unwrap_or_else(|| json!({}));
    match method.as_str() {
        "room.create" => match serde_json::from_value::<CreateRoomReq>(params) {
            Ok(req) => return room_create(State(st), Json(req)).await,
            Err(e) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": { "code": "bad_request", "message": e.to_string() } })),
                )
                    .into_response();
            }
        },
        "room.join" => match serde_json::from_value::<JoinRoomReq>(params) {
            Ok(req) => return room_join(State(st), peer, Json(req)).await,
            Err(e) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": { "code": "bad_request", "message": e.to_string() } })),
                )
                    .into_response();
            }
        },
        "room.list" => return room_list(State(st)).await.into_response(),
        "room.snapshot" => match serde_json::from_value::<TokenRoomArg>(params) {
            Ok(arg) => return room_snapshot(State(st), Json(arg)).await,
            Err(e) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": { "code": "bad_request", "message": e.to_string() } })),
                )
                    .into_response();
            }
        },
        "room.cmd" => match serde_json::from_value::<RoomCmdReq>(params) {
            Ok(req) => return room_cmd(State(st), Json(req)).await,
            Err(e) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": { "code": "bad_request", "message": e.to_string() } })),
                )
                    .into_response();
            }
        },
        "room.step" => match serde_json::from_value::<RoomStepReq>(params) {
            Ok(req) => return room_step(State(st), Json(req)).await,
            Err(e) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": { "code": "bad_request", "message": e.to_string() } })),
                )
                    .into_response();
            }
        },
        "room.clock" => match serde_json::from_value::<RoomClockReq>(params) {
            Ok(req) => return room_clock(State(st), Json(req)).await,
            Err(e) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": { "code": "bad_request", "message": e.to_string() } })),
                )
                    .into_response();
            }
        },
        "room.toggle_ai" => match serde_json::from_value::<RoomToggleAiReq>(params) {
            Ok(req) => return room_toggle_ai(State(st), Json(req)).await,
            Err(e) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": { "code": "bad_request", "message": e.to_string() } })),
                )
                    .into_response();
            }
        },
        "room.reload_lua" => return room_reload_lua(State(st)).await,
        "room.rollback" => match serde_json::from_value::<TokenRoomArg>(params) {
            Ok(arg) => return room_rollback(State(st), Json(arg)).await,
            Err(e) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": { "code": "bad_request", "message": e.to_string() } })),
                )
                    .into_response();
            }
        },
        _ => {}
    }

    // Strict Classic RPC whitelist (prevents untrusted arbitrary methods or V2 bypass).
    const CLASSIC_WHITELIST: &[&str] = &[
        "system.info",
        "system.reload_scripts",
        "rules.catalog",
        "saves.list",
        "saves.new",
        "saves.load",
        "saves.checkpoint",
        "saves.delete",
        "game.act",
        "game.legal_actions",
        "game.ledgers",
        "game.events",
        "ship.evaluate",
        "ai.preview",
        "ai.run",
        "ai.decisions",
        "sim.headless_benchmark",
    ];
    if !CLASSIC_WHITELIST.contains(&method.as_str()) {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": { "code": "unknown_method", "message": format!("未授权或未知 RPC 方法: {method}") } })),
        )
            .into_response();
    }

    match st.app.dispatch(&method, params) {
        Ok(result) => (StatusCode::OK, Json(result)).into_response(),
        Err(err) => {
            let status = StatusCode::from_u16(err.http_status())
                .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
            (
                status,
                Json(json!({
                    "error": {
                        "code": err.code(),
                        "message": err.to_string(),
                    }
                })),
            )
                .into_response()
        }
    }
}

pub fn router(state: ServerState, web_dir: PathBuf) -> Router {
    Router::new()
        .route("/api/health", get(health))
        .route("/api/v2/schema", get(v2_schema))
        .route("/api/v2/catalog", get(v2_catalog))
        .route("/api/room.create", post(room_create))
        .route("/api/room.join", post(room_join))
        .route("/api/room.list", post(room_list))
        .route("/api/room.snapshot", post(room_snapshot))
        .route("/api/room.cmd", post(room_cmd))
        .route("/api/room.step", post(room_step))
        .route("/api/room.clock", post(room_clock))
        .route("/api/room.toggle_ai", post(room_toggle_ai))
        .route("/api/room.reload_lua", post(room_reload_lua))
        .route("/api/room.rollback", post(room_rollback))
        .route("/api/v2/blueprint.preview", post(v2_blueprint_preview))
        .route("/api/v2/component.preview", post(v2_component_preview))
        .route("/api/v2/ship_layout.preview", post(v2_ship_layout_preview))
        .route("/api/v2/ship_deck.preview", post(v2_ship_deck_preview))
        .route("/api/v2/ship_refit.preview", post(v2_ship_refit_preview))
        .route("/api/v2/order.quote", post(v2_order_quote))
        .route("/ws/rooms/{room_id}", get(ws_room_route))
        .route("/api/{method}", post(rpc_dispatch))
        .with_state(state)
        .fallback_service(ServeDir::new(web_dir).append_index_html_on_directories(true))
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    let mut cfg = AppConfig::from_root(&cli.root);
    if let Some(db) = cli.db {
        cfg.db_path = db;
    }
    let v2_db_path = cfg
        .db_path
        .parent()
        .unwrap_or_else(|| std::path::Path::new("."))
        .join("starcompany_v2.sqlite");
    let scripts_dir = cfg.scripts_dir.clone();
    let web_dir = cli.root.join("web");

    let addr: SocketAddr = format!("{}:{}", cli.host, cli.port)
        .parse()
        .expect("无效的监听地址");
    let allow_lan = cli.allow_lan_origins || !addr.ip().is_loopback();
    let origin_policy = Arc::new(OriginPolicy {
        allow_lan,
        extra_origins: cli.allow_origins,
    });

    let app = Arc::new(AppService::new(cfg).expect("初始化 StarCompany Classic 服务失败"));
    let rooms = Arc::new(RoomManager::new(v2_db_path, scripts_dir));
    let restored_count = rooms.list_rooms().len();
    let state = ServerState {
        app,
        rooms,
        origin_policy,
    };

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("端口绑定失败");
    println!(
        "StarCompany V2 双人联机与 Web 控制台已启动: http://{addr}/ (CPU 线程: {}, 恢复持久化房间: {}, LAN Origin: {})",
        rayon::current_num_threads(),
        restored_count,
        if allow_lan { "已开启" } else { "仅本机" }
    );
    axum::serve(
        listener,
        router(state, web_dir).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await
    .expect("HTTP 服务异常退出");
}
