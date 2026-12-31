//! Web HTTP + WebSocket server hosting the native `web/` frontend and the V2 Asymmetric
//! Two-Player Multiplayer Authoritative Room Server (`/api/room.*` + `/ws/rooms/{room_id}`).

mod dev_reload;
mod room;
mod ws;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::{ConnectInfo, FromRequestParts, Path, State};
use axum::http::request::Parts;
use axum::http::{Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use clap::Parser;
use serde::Deserialize;
use serde_json::{json, Value};
use tower_http::services::ServeDir;

use crate::dev_reload::{UiHotReloadHub, UiReloadKind};
use crate::room::{
    CreateRoomReq, JoinRoomReq, RoomClockReq, RoomCmdReq, RoomManager, RoomStepReq, RoomToggleAiReq,
};
use crate::ws::OriginPolicy;

#[derive(Clone)]
pub struct ServerState {
    pub rooms: Arc<RoomManager>,
    pub origin_policy: Arc<OriginPolicy>,
    pub ui_reload: Arc<UiHotReloadHub>,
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
    /// 显式开启前端 UI 热重载（监听 web/ 并提供 SSE 推送与无缓存 ESM/CSS 热替换；本机回环默认开启）
    #[arg(long, conflicts_with = "no_ui_hot_reload")]
    ui_hot_reload: bool,
    /// 显式关闭前端 UI 热重载
    #[arg(long, conflicts_with = "ui_hot_reload")]
    no_ui_hot_reload: bool,
}

async fn health(State(st): State<ServerState>) -> impl IntoResponse {
    Json(json!({
        "ok": true,
        "app": "StarCompany",
        "v2_multiplayer": true,
        "cpu_threads": rayon::current_num_threads(),
        "lua_v2_revision": st.rooms.lua_revision(),
        "ui_hot_reload": st.ui_reload.enabled(),
        "ui_hot_gen": st.ui_reload.current_gen(),
    }))
}

async fn dev_ui_status(State(st): State<ServerState>) -> impl IntoResponse {
    Json(st.ui_reload.status())
}

async fn dev_ui_events(State(st): State<ServerState>) -> Response {
    Arc::clone(&st.ui_reload).sse_response()
}

#[derive(Debug, Default, Deserialize)]
struct DevUiReloadReq {
    #[serde(default)]
    kind: Option<UiReloadKind>,
    #[serde(default)]
    files: Vec<String>,
}

async fn dev_ui_reload(
    State(st): State<ServerState>,
    MaybePeerAddr(peer): MaybePeerAddr,
    body: Option<Json<DevUiReloadReq>>,
) -> Response {
    if !st.ui_reload.enabled() {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": { "code": "hot_reload_disabled", "message": "前端热重载未开启" } })),
        )
            .into_response();
    }
    if peer.is_some_and(|addr| !addr.ip().is_loopback()) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": { "code": "loopback_only", "message": "仅允许本机触发前端热重载" } })),
        )
            .into_response();
    }
    let req = body.map(|Json(v)| v).unwrap_or_default();
    let event = match req.kind {
        Some(kind) => st.ui_reload.emit_manual(kind, req.files),
        None => {
            if !req.files.is_empty() {
                st.ui_reload
                    .emit_files(req.files)
                    .unwrap_or_else(|| st.ui_reload.emit_manual(UiReloadKind::Js, Vec::new()))
            } else {
                st.ui_reload.emit_manual(UiReloadKind::Js, Vec::new())
            }
        }
    };
    (StatusCode::OK, Json(json!({ "ok": true, "event": event }))).into_response()
}

async fn serve_hot_web(State(st): State<ServerState>, method: Method, uri: Uri) -> Response {
    st.ui_reload.serve_web_request(&method, &uri).await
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

/// Self-describing unified V2 command schema shared by Web UI and headless `sc-cli`
/// (including live hot-reloaded `custom_commands.json` entries!).
async fn v2_schema(State(st): State<ServerState>) -> impl IntoResponse {
    let active_data = st.rooms.current_data();
    Json(json!({
        "schema_version": sc_core::v2::types::V2_SCHEMA_VERSION,
        "bundle_hash": active_data.bundle_hash,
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
            "component_preview": "POST /api/v2/component.preview",
            "ship_layout_preview": "POST /api/v2/ship_layout.preview",
            "ship_deck_preview": "POST /api/v2/ship_deck.preview",
            "ship_refit_preview": "POST /api/v2/ship_refit.preview",
            "society_preview": "POST /api/v2/society.preview",
            "explain": "POST /api/v2/explain",
            "order_quote": "POST /api/v2/order.quote",
            "ws_stream": "GET /ws/rooms/{room_id}"
        },
        "commands": sc_core::v2::types::SeatCommand::schema_catalog_with_data(&active_data),
    }))
}

async fn v2_catalog(State(st): State<ServerState>) -> impl IntoResponse {
    Json(st.rooms.catalog_json())
}

async fn room_list(State(st): State<ServerState>) -> impl IntoResponse {
    let rooms = st.rooms.list_rooms();
    Json(json!({ "rooms": rooms }))
}

#[derive(Deserialize)]
struct ExplainRequest {
    room_id: String,
    token: String,
    kind: String,
    id: String,
}

async fn v2_explain(State(st): State<ServerState>, Json(req): Json<ExplainRequest>) -> Response {
    match st.rooms.explain(&req.room_id, &req.token, req.kind, req.id).await {
        Some(response) => Json(response).into_response(),
        None => (StatusCode::FORBIDDEN, Json(json!({"error":{"message":"当前席位无此项情报"}}))).into_response(),
    }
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
    #[serde(default)]
    thruster_tier: Option<u8>,
    #[serde(default)]
    armor_tier: Option<u8>,
    #[serde(default)]
    weapon_tier: Option<u8>,
    #[serde(default)]
    automation_tier: Option<u8>,
    #[serde(default)]
    process_id: Option<String>,
    #[serde(default)]
    slots: Option<Vec<sc_core::v2::types::BlueprintSlotInstallV2>>,
    #[serde(default)]
    auto_preset: Option<String>,
}

/// Authoritative Pure-Rust V2 Blueprint CAD Preview (`ZERO` math in frontend JS!).
/// Supports BOTH slot-topology custom component layouts (`slots: Some(...)` or `auto_preset`)
/// and legacy tier parameters.
async fn v2_blueprint_preview(
    State(st): State<ServerState>,
    Json(req): Json<BlueprintPreviewReq>,
) -> impl IntoResponse {
    let ((active_data, _), corp_state) =
        st.rooms.preview_context(req.room_id.as_deref(), req.token.as_deref());

    let layout =
        sc_core::v2::corp_industry::hull_slot_layout_with_data(&active_data, req.hull_class);
    let max_tier = active_data
        .u32_at(
            "/shipbuilding/workshops_and_yards/preview_defaults/max_legacy_tier",
            3,
        )
        .clamp(1, 6) as u8;
    let default_tier = active_data
        .u32_at(
            "/shipbuilding/workshops_and_yards/preview_defaults/default_legacy_tier",
            1,
        )
        .clamp(1, u32::from(max_tier)) as u8;
    let default_auto_tier = active_data
        .u32_at(
            "/shipbuilding/workshops_and_yards/preview_defaults/default_automation_tier",
            0,
        )
        .min(u32::from(max_tier)) as u8;
    let thruster_tier = req.thruster_tier.unwrap_or(default_tier);
    let armor_tier = req.armor_tier.unwrap_or(default_tier);
    let weapon_tier = req.weapon_tier.unwrap_or(default_tier);
    let automation_tier = req.automation_tier.unwrap_or(default_auto_tier);
    let process_id = req.process_id.unwrap_or_else(|| {
        active_data
            .str_at(
                "/shipbuilding/workshops_and_yards/preview_defaults/default_process_id",
                "proc_standard",
            )
            .to_string()
    });
    let heavy_armor_min_tier = active_data
        .u32_at(
            "/shipbuilding/workshops_and_yards/preview_defaults/heavy_armor_role_min_tier",
            2,
        )
        .max(1) as u8;
    let high_auto_min_tier = active_data
        .u32_at(
            "/shipbuilding/workshops_and_yards/preview_defaults/high_auto_role_min_tier",
            2,
        )
        .max(1) as u8;
    let (used_slots, specs) = if let Some(preset) = req.auto_preset.as_deref() {
        let unknown_fb = active_data.str_at(
            "/shipbuilding/workshops_and_yards/preview_defaults/unknown_preset_fallback_role",
            "balanced",
        );
        let mapped_ptr = format!(
            "/shipbuilding/workshops_and_yards/preview_defaults/preset_to_role/{preset}"
        );
        let role = active_data.str_at(&mapped_ptr, unknown_fb);
        let synth = sc_core::v2::corp_industry::synthesize_slots_for_role_with_data(
            &active_data,
            corp_state.as_ref(),
            req.hull_class,
            role,
        );
        let s = sc_core::v2::corp_industry::evaluate_modular_blueprint_specs_with_data(
            &active_data,
            corp_state.as_ref(),
            req.hull_class,
            &synth,
            &process_id,
        );
        (synth, s)
    } else if let Some(ref custom_slots) = req.slots {
        let s = sc_core::v2::corp_industry::evaluate_modular_blueprint_specs_with_data(
            &active_data,
            corp_state.as_ref(),
            req.hull_class,
            custom_slots,
            &process_id,
        );
        (custom_slots.clone(), s)
    } else {
        let role = if armor_tier >= heavy_armor_min_tier {
            active_data.str_at(
                "/shipbuilding/workshops_and_yards/preview_defaults/heavy_armor_role",
                "heavy_brawler",
            )
        } else if automation_tier >= high_auto_min_tier {
            active_data.str_at(
                "/shipbuilding/workshops_and_yards/preview_defaults/high_auto_role",
                "automated_expedition",
            )
        } else {
            active_data.str_at(
                "/shipbuilding/workshops_and_yards/preview_defaults/default_role",
                "balanced",
            )
        };
        let synth = sc_core::v2::corp_industry::synthesize_slots_for_role_with_data(
            &active_data,
            corp_state.as_ref(),
            req.hull_class,
            role,
        );
        let s = sc_core::v2::military::compute_frozen_blueprint_specs_for_data(
            &active_data,
            req.hull_class,
            thruster_tier.clamp(1, max_tier),
            armor_tier.clamp(1, max_tier),
            weapon_tier.clamp(1, max_tier),
            automation_tier.clamp(0, max_tier),
            &process_id,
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
    #[serde(default)]
    process_id: Option<String>,
    intensity_bp: u16,
    tuning_bp: u16,
}

/// Authoritative Pure-Rust Component Prototype CAD Preview (`use_true == false` strictly enforced!).
async fn v2_component_preview(
    State(st): State<ServerState>,
    Json(req): Json<ComponentPreviewReq>,
) -> impl IntoResponse {
    let ((active_data, active_luts), corp_state) =
        st.rooms.preview_context(req.room_id.as_deref(), req.token.as_deref());
    let process_id = req.process_id.unwrap_or_else(|| {
        active_data
            .str_at(
                "/shipbuilding/workshops_and_yards/preview_defaults/default_process_id",
                "proc_standard",
            )
            .to_string()
    });
    let resp = sc_core::v2::corp_science::preview_component_design_with_bundle(
        &active_data, Some(&active_luts),
        corp_state.as_ref(),
        req.category,
        &req.subtype,
        req.material_family,
        &process_id,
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
    let ((active_data, _), corp_state) =
        st.rooms.preview_context(req.room_id.as_deref(), req.token.as_deref());
    let target_chassis = req
        .chassis
        .or_else(|| req.layout.as_ref().map(|l| l.chassis))
        .unwrap_or(sc_core::v2::ship_blocks::BlockChassisTier::Capital);
    let base_layout = if let Some(preset) = req.preset.as_deref() {
        sc_core::v2::ship_blocks::synthesize_preset_layout_with_data(
            &active_data,
            target_chassis,
            preset,
        )
    } else if let Some(mut custom) = req.layout {
        if let Some(ch) = req.chassis {
            if custom.chassis != ch {
                custom = sc_core::v2::ship_blocks::synthesize_preset_layout_with_data(
                    &active_data,
                    ch,
                    "armed_merchantman",
                );
            }
        }
        custom
    } else {
        sc_core::v2::ship_blocks::synthesize_preset_layout_with_data(
            &active_data,
            target_chassis,
            "armed_merchantman",
        )
    };
    let resp = sc_core::v2::ship_blocks::preview_ship_macro_layout_with_data(
        &active_data,
        corp_state.as_ref(),
        base_layout,
        req.apply_fix_index,
    );
    Json(resp)
}

#[derive(Debug, Deserialize)]
struct ShipDeckPreviewReq {
    room_id: Option<String>,
    token: Option<String>,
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
/// Zero JS physics, gravity, armor, or coordinate math! Honors live `lua-reload` topologies & Lua formulas!
async fn v2_ship_deck_preview(
    State(st): State<ServerState>,
    Json(req): Json<ShipDeckPreviewReq>,
) -> impl IntoResponse {
    let ((active_data, _), _) =
        st.rooms.preview_context(req.room_id.as_deref(), req.token.as_deref());
    let target_chassis = req
        .chassis
        .or_else(|| req.deck_layout.as_ref().map(|l| l.chassis))
        .unwrap_or(sc_core::v2::ship_blocks::BlockChassisTier::Capital);
    let mut layout = if let Some(preset) = req.preset.as_deref() {
        sc_core::v2::ship::synthesize_multideck_preset_with_data(&active_data, target_chassis, preset)
    } else if let Some(mut custom) = req.deck_layout {
        if let Some(ch) = req.chassis {
            if custom.chassis != ch {
                custom =
                    sc_core::v2::ship::synthesize_multideck_preset_with_data(&active_data, ch, "dreadnought");
            }
        }
        custom
    } else {
        sc_core::v2::ship::synthesize_multideck_preset_with_data(&active_data, target_chassis, "dreadnought")
    };

    if let Some(fix_idx) = req.apply_repair_index {
        let plans = sc_core::v2::ship::suggest_deck_repairs_with_data(&active_data, &layout);
        if let Some(chosen) = plans.get(fix_idx) {
            layout = chosen.patched_layout.clone();
        }
    }

    let geometry = sc_core::v2::ship::build_deck_geometry_with_data(&active_data, layout.chassis);
    let evaluation = sc_core::v2::ship::evaluate_deck_layout_with_data(&active_data, &layout);
    let repairs = if evaluation.valid {
        Vec::new()
    } else {
        sc_core::v2::ship::suggest_deck_repairs_with_data(&active_data, &layout)
    };
    let catalog = sc_core::v2::ship::build_deck_module_catalog_with_data(&active_data);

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
struct WargearPreviewReq {
    room_id: String,
    token: String,
    warrior_id: String,
    #[serde(default)]
    slot_items: std::collections::BTreeMap<String, Option<String>>,
}

/// Authoritative Pure-Rust/Lua Live 6-Slot Wargear Loadout Preview (`POST /api/v2/wargear.preview`, zero JS math!).
async fn v2_wargear_preview(
    State(st): State<ServerState>,
    Json(req): Json<WargearPreviewReq>,
) -> Response {
    match st
        .rooms
        .preview_wargear_loadout(&req.room_id, &req.token, req.warrior_id, req.slot_items)
        .await
    {
        Ok(resp) => Json(resp).into_response(),
        Err(msg) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error_zh": msg })),
        )
            .into_response(),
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

#[derive(Debug, Deserialize)]
struct SocietyPreviewReq {
    room_id: String,
    token: String,
    cmd: sc_core::v2::types::SeatCommand,
    #[serde(default = "default_society_horizon")]
    horizon_months: u16,
}

fn default_society_horizon() -> u16 {
    6
}

/// Authoritative Pure-Rust `vtruth`-isolated Social Academy & Royal Council Preview (`POST /api/v2/society.preview`).
async fn v2_society_preview(
    State(st): State<ServerState>,
    Json(req): Json<SocietyPreviewReq>,
) -> Response {
    match st
        .rooms
        .preview_society(&req.room_id, &req.token, req.cmd, req.horizon_months)
        .await
    {
        Ok(resp) => Json(resp).into_response(),
        Err(msg) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error_zh": msg })),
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
        _ => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": { "code": "unknown_method", "message": format!("未授权或未知 V2 RPC 方法: {method}") } })),
        )
            .into_response(),
    }
}

pub fn router(state: ServerState, web_dir: PathBuf) -> Router {
    let hot_reload = state.ui_reload.enabled();
    let api = Router::new()
        .route("/api/health", get(health))
        .route("/api/dev/ui-status", get(dev_ui_status))
        .route("/api/dev/ui-events", get(dev_ui_events))
        .route("/api/dev/ui-reload", post(dev_ui_reload))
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
        .route("/api/v2/wargear.preview", post(v2_wargear_preview))
        .route("/api/v2/society.preview", post(v2_society_preview))
        .route("/api/v2/explain", post(v2_explain))
        .route("/api/v2/order.quote", post(v2_order_quote))
        .route("/ws/rooms/{room_id}", get(ws_room_route))
        .route("/api/{method}", post(rpc_dispatch));

    if hot_reload {
        api.fallback(serve_hot_web).with_state(state)
    } else {
        api.with_state(state)
            .fallback_service(ServeDir::new(web_dir).append_index_html_on_directories(true))
    }
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    let v2_db_path = cli
        .db
        .unwrap_or_else(|| cli.root.join("local").join("starcompany_v2.sqlite"));
    let scripts_dir = cli.root.join("scripts");
    let web_dir = cli.root.join("web");

    let addr: SocketAddr = format!("{}:{}", cli.host, cli.port)
        .parse()
        .expect("无效的监听地址");
    let allow_lan = cli.allow_lan_origins || !addr.ip().is_loopback();
    let ui_hot_reload_enabled = if cli.no_ui_hot_reload {
        false
    } else if cli.ui_hot_reload {
        true
    } else {
        addr.ip().is_loopback()
    };
    let origin_policy = Arc::new(OriginPolicy {
        allow_lan,
        extra_origins: cli.allow_origins,
    });

    let rooms = Arc::new(RoomManager::new(v2_db_path, scripts_dir));
    let ui_reload = UiHotReloadHub::new(web_dir.clone(), ui_hot_reload_enabled);
    let restored_count = rooms.list_rooms().len();
    let state = ServerState {
        rooms,
        origin_policy,
        ui_reload,
    };

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("端口绑定失败");
    println!(
        "StarCompany V2 双人联机与 Web 控制台已启动: http://{addr}/ (CPU 线程: {}, 恢复持久化房间: {}, LAN Origin: {}, 前端热重载: {})",
        rayon::current_num_threads(),
        restored_count,
        if allow_lan { "已开启" } else { "仅本机" },
        if ui_hot_reload_enabled {
            "已开启 (监听 web/)"
        } else {
            "已关闭"
        }
    );
    axum::serve(
        listener,
        router(state, web_dir).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await
    .expect("HTTP 服务异常退出");
}
