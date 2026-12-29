//! `sc-cli` — Headless Agent & Terminal Client for StarCompany.
//!
//! Architecture Invariant (Single Authoritative Interface):
//! - Uses the EXACT SAME `SeatCommand` enum, `SeatView` projection, and `RoomActor` execution
//!   pipeline as the Web browser UI.
//! - Any command submitted here executes atomically inside `sc-server`, persists to SQLite,
//!   and immediately broadcasts live `Patch` / `ClockState` updates to all open browser UIs.
//! - `sc-cli cmd <type> key=val ...` is dynamically schema-driven from `SeatCommand::schema_catalog()`,
//!   so every new gameplay feature added to `SeatCommand` works in CLI immediately without drift.

mod http;
mod render;
mod session;

use std::io::{self, BufRead};
use std::path::PathBuf;

use clap::{Parser, Subcommand};
use futures_util::{SinkExt, StreamExt};
use sc_core::v2::types::{CommandSchemaSpec, SeatCommand};
use serde_json::{json, Map, Value};
use tokio_tungstenite::tungstenite::Message as WsMessage;

use crate::session::{default_session_path, load_session, save_session, CliSession};

#[derive(Debug, Parser)]
#[command(
    name = "sc-cli",
    about = "StarCompany 无头 CLI / Agent 控制端（与 Web 界面共享同一套权威接口并实时同步）"
)]
struct Cli {
    /// Server base URL (default: $SC_SERVER, saved session, or http://127.0.0.1:8765)
    #[arg(long, global = true)]
    server: Option<String>,

    /// Room ID override (default: $SC_ROOM or saved session)
    #[arg(long, global = true)]
    room: Option<String>,

    /// Seat role override: lord | corp (default: $SC_ROLE or saved session)
    #[arg(long, global = true)]
    role: Option<String>,

    /// Seat access token override (default: $SC_TOKEN or saved session)
    #[arg(long, global = true)]
    token: Option<String>,

    /// Path to CLI session state file (default: ~/.starcompany/cli_session.json)
    #[arg(long, global = true)]
    session: Option<PathBuf>,

    /// Output strict machine-parseable JSON instead of compact Agent text
    #[arg(long, global = true)]
    json: bool,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Check server health, CPU threads, and Lua rules revision
    Health,

    /// Show self-describing SeatCommand schema (all legal commands, fields, and examples)
    Schema {
        /// Filter by seat: lord | corp | shared
        #[arg(long)]
        seat: Option<String>,
        /// Filter to a single command name (e.g. build_planet_district)
        #[arg(long)]
        cmd: Option<String>,
        /// Read schema locally from compiled sc-core without calling sc-server
        #[arg(long)]
        offline: bool,
    },

    /// Create, list, join, or attach (co-pilot sync) to V2 multiplayer rooms
    Room {
        #[command(subcommand)]
        action: RoomCmd,
    },

    /// Switch active seat (`lord` or `corp`) in the local saved session
    Use {
        /// Target seat: lord | corp
        role: String,
    },

    /// Inspect current seat state (compact tactical summary or full SeatView JSON)
    State {
        /// Section: summary | map | planets | court | fiscal | markets | fleets | contracts | corp | science | workshops | logistics | diplomacy | tutorial | logs | full
        #[arg(long, default_value = "summary")]
        section: String,
    },

    /// Execute ANY SeatCommand (same schema as Web UI) and sync live to all open browsers
    Cmd {
        /// Command type name (e.g. build_planet_district, set_commodity_tariff_fine, survey_system)
        command_type: Option<String>,
        /// Key=value field arguments (auto-typed via SeatCommand::schema_catalog())
        args: Vec<String>,
        /// Pass complete raw SeatCommand JSON directly (alternative to positional type + key=value)
        #[arg(long = "raw-json")]
        raw_json: Option<String>,
        /// Optional idempotency nonce
        #[arg(long)]
        nonce: Option<u64>,
    },

    /// Execute a JSONL batch of commands / step directives sequentially from file or stdin (`-`)
    Batch {
        /// JSONL file path or `-` for stdin
        #[arg(long, default_value = "-")]
        file: String,
        /// Stop immediately if any command returns ok=false
        #[arg(long)]
        stop_on_error: bool,
    },

    /// Advance simulation by 1..360 days synchronously and broadcast live updates to open browsers
    Step {
        /// Number of days to advance (default: 1; use 30 for 1 month)
        #[arg(default_value_t = 1)]
        days: u32,
        /// Automatically pause running clock first if a browser currently has the clock playing
        #[arg(long)]
        pause: bool,
    },

    /// Control shared simulation clock (synced live with browser HUD)
    Clock {
        /// Action: pause | play
        action: String,
        /// Speed tier 1..5 (used with `play`)
        #[arg(long, default_value_t = 1)]
        speed: u8,
    },

    /// Toggle deterministic AI controller on own seat or partner seat
    Ai {
        /// on | off
        mode: String,
        /// Toggle partner seat instead of current seat
        #[arg(long)]
        partner: bool,
    },

    /// Hot-reload Layer-1 JSON data & Layer-2 Lua scripts across all active rooms
    #[command(alias = "data-reload")]
    LuaReload,

    /// Fetch compiled Layer-1/2 data catalog summary from `/api/v2/catalog`
    Catalog,

    /// Offline full validation of Layer-1 JSON (`data/v2`), Layer-2 Lua (`scripts/v2`), LUT baking & mods
    ModCheck {
        #[arg(long, default_value = "data/v2")]
        data_dir: std::path::PathBuf,
        #[arg(long, default_value = "scripts/v2")]
        scripts_dir: std::path::PathBuf,
        /// Optional mod directories (repeatable: `--mod mods/my_mod`)
        #[arg(long = "mod")]
        mods: Vec<std::path::PathBuf>,
    },

    /// Roll back current room to last verified monthly snapshot
    Rollback,

    /// Pure-Rust blueprint engineering preview (identical to Blueprint Sandbox UI; supports modular slots & presets)
    BlueprintPreview {
        #[arg(long, default_value = "corvette")]
        hull: String,
        #[arg(long, default_value_t = 1)]
        thruster: u8,
        #[arg(long, default_value_t = 1)]
        armor: u8,
        #[arg(long, default_value_t = 1)]
        weapon: u8,
        #[arg(long, default_value_t = 0)]
        automation: u8,
        #[arg(long, default_value = "proc_standard")]
        process: String,
        /// Optional JSON array of slot installs `[{"slot_id":"stern_1","component_id":"comp_1"},...]`
        #[arg(long)]
        slots: Option<String>,
        /// Optional auto slot synthesis preset (`standard` | `heavy_armor` | `high_auto`)
        #[arg(long)]
        auto_preset: Option<String>,
    },

    /// Pure-Rust component prototype CAD preview (identical to Science Lab workbench, strict fitted-only model)
    ComponentPreview {
        #[arg(long, default_value = "thruster")]
        category: String,
        #[arg(long, default_value = "plasma_pinch")]
        subtype: String,
        #[arg(long, default_value = "superalloy")]
        material: String,
        #[arg(long, default_value = "proc_standard")]
        process: String,
        #[arg(long, default_value_t = 5800)]
        intensity_bp: u16,
        #[arg(long, default_value_t = 5800)]
        tuning_bp: u16,
    },

    /// Read-only ship costs and raw material prices. Building automatically orders inputs.
    OrderQuote {
        #[arg(long)]
        blueprint: String,
        #[arg(long)]
        contract: Option<String>,
        #[arg(long, default_value = "export")]
        deployment: String,
        #[arg(long, default_value = "auto_cheapest")]
        channel: String,
    },

    /// Read-only Social Academy & Royal Council Diagnostic Preview (calls POST /api/v2/society.preview)
    SocietyPreview {
        /// Raw JSON SeatCommand to preview (e.g. start_social_pilot / offer_capital_compact / amend_council_charter)
        #[arg(long)]
        cmd_json: String,
        #[arg(long, default_value_t = 6)]
        horizon_months: u16,
    },

    /// Live WebSocket observer stream (prints real-time UI/clock changes without stealing human seat)
    Watch {
        /// Stop after receiving N frames (omit to stream until Ctrl-C)
        #[arg(long)]
        max_events: Option<usize>,
    },
}

#[derive(Debug, Subcommand)]
enum RoomCmd {
    /// List active & persisted V2 rooms on the server
    List,

    /// Create a new V2 room, save tokens locally, and print browser sync URLs
    Create {
        #[arg(long, default_value = "星海战局")]
        name: String,
        #[arg(long, default_value_t = 48)]
        systems: u16,
        #[arg(long, default_value_t = 4)]
        empires: u8,
        #[arg(long)]
        seed: Option<String>,
        #[arg(long, default_value = "lord")]
        role: String,
        #[arg(long, default_value = "天枢星际帝国")]
        lord_name: String,
        #[arg(long, default_value = "圣铸轨道垄断集团")]
        corp_name: String,
        #[arg(long)]
        lord_ai: bool,
        #[arg(long)]
        corp_ai: bool,
        #[arg(long)]
        tutorial: bool,
        #[arg(long, default_value = "coop_flexible")]
        clock_mode: String,
    },

    /// Join an existing room on a specific role
    Join {
        room_id: String,
        #[arg(long, default_value = "lord")]
        role: String,
        #[arg(long)]
        player_name: Option<String>,
        /// Allow attaching on loopback even if a browser is already connected to this seat
        #[arg(long)]
        copilot: bool,
    },

    /// Attach as local co-pilot to a room already open in the browser (live bidirectional sync)
    Attach {
        room_id: String,
        #[arg(long, default_value = "lord")]
        role: String,
    },
}

fn server_url_for(cli: &Cli, sess: &CliSession) -> String {
    cli.server
        .clone()
        .or_else(|| std::env::var("SC_SERVER").ok().filter(|s| !s.trim().is_empty()))
        .or_else(|| sess.server.clone())
        .unwrap_or_else(|| "http://127.0.0.1:8765".to_string())
}

fn parse_typed_arg(raw: &str, field_ty: Option<&str>) -> Value {
    let trimmed = raw.trim();
    if trimmed == "null" {
        return Value::Null;
    }
    if let Some(ty) = field_ty {
        if ty == "bool" {
            return match trimmed.to_ascii_lowercase().as_str() {
                "true" | "1" | "yes" | "on" => Value::Bool(true),
                "false" | "0" | "no" | "off" => Value::Bool(false),
                _ => Value::String(trimmed.to_string()),
            };
        }
        if ty.starts_with("array<") {
            if trimmed.starts_with('[') {
                if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
                    return v;
                }
            }
            if trimmed.is_empty() {
                return Value::Array(Vec::new());
            }
            let numeric_items = ty.contains("u8")
                || ty.contains("u16")
                || ty.contains("u32")
                || ty.contains("i32")
                || ty.contains("i64");
            return Value::Array(
                trimmed
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|part| {
                        if numeric_items {
                            if let Ok(n) = part.parse::<i64>() {
                                return json!(n);
                            }
                        }
                        Value::String(part.to_string())
                    })
                    .collect(),
            );
        }
        if ty.starts_with("object") || ty.starts_with("map<") {
            if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
                return v;
            }
            if ty.starts_with("map<") && trimmed.contains(':') {
                let mut m = Map::new();
                for entry in trimmed.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    if let Some((mk, mv)) = entry.split_once(':') {
                        m.insert(mk.trim().to_string(), Value::String(mv.trim().to_string()));
                    }
                }
                if !m.is_empty() {
                    return Value::Object(m);
                }
            }
        }
        if ty.starts_with("i32")
            || ty.starts_with("i64")
            || ty.starts_with("u8")
            || ty.starts_with("u16")
            || ty.starts_with("u32")
            || ty == "number"
        {
            if let Ok(n) = trimmed.parse::<i64>() {
                return json!(n);
            }
            if let Ok(f) = trimmed.parse::<f64>() {
                return json!(f);
            }
        }
        if ty == "string" || ty.starts_with("enum(") {
            return Value::String(trimmed.to_string());
        }
    }

    // Generic fallback when schema field isn't explicitly matched
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
            return v;
        }
    }
    if trimmed == "true" {
        return Value::Bool(true);
    }
    if trimmed == "false" {
        return Value::Bool(false);
    }
    if let Ok(n) = trimmed.parse::<i64>() {
        return json!(n);
    }
    if let Ok(f) = trimmed.parse::<f64>() {
        return json!(f);
    }
    Value::String(trimmed.to_string())
}

fn build_seat_command(
    command_type: Option<&str>,
    kv_args: &[String],
    raw_json: Option<&str>,
    schema_override: Option<&[CommandSchemaSpec]>,
) -> Result<Value, String> {
    let val = if let Some(raw) = raw_json {
        serde_json::from_str::<Value>(raw)
            .map_err(|e| format!("--raw-json 解析失败: {e}"))?
    } else {
        let cmd_name = command_type.ok_or_else(|| {
            "请提供命令名（如 `sc-cli cmd build_planet_district planet_id=pl_0 district=mining`）或 `--raw-json`；运行 `sc-cli schema` 查看全部命令".to_string()
        })?;
        let builtin_catalog = SeatCommand::schema_catalog();
        let is_builtin = builtin_catalog.iter().any(|s| s.command == cmd_name);
        let default_full = SeatCommand::schema_catalog_with_data(
            sc_v2_data::types::CompiledV2Data::official_base_static(),
        );
        let catalog: &[CommandSchemaSpec] = schema_override.unwrap_or(&default_full);
        let spec = catalog.iter().find(|s| s.command == cmd_name);

        if is_builtin {
            let mut obj = Map::new();
            obj.insert("type".to_string(), Value::String(cmd_name.to_string()));
            for pair in kv_args {
                let (k, v) = pair.split_once('=').ok_or_else(|| {
                    format!("参数格式必须为 key=value（收到: '{pair}'）")
                })?;
                let field_ty = spec
                    .and_then(|sp| sp.fields.iter().find(|f| f.name == k))
                    .map(|f| f.ty.as_str());
                obj.insert(k.to_string(), parse_typed_arg(v, field_ty));
            }
            Value::Object(obj)
        } else {
            // Zero-recompile dynamic custom command (`custom_commands.json` + `custom_actions.lua`):
            // wrap key=value pairs automatically into `SeatCommand::CustomAction`!
            let mut params = Map::new();
            for pair in kv_args {
                let (k, v) = pair.split_once('=').ok_or_else(|| {
                    format!("参数格式必须为 key=value（收到: '{pair}'）")
                })?;
                let field_ty = spec
                    .and_then(|sp| sp.fields.iter().find(|f| f.name == k))
                    .map(|f| f.ty.as_str());
                params.insert(k.to_string(), parse_typed_arg(v, field_ty));
            }
            json!({
                "type": "custom_action",
                "action_id": cmd_name,
                "params": params,
            })
        }
    };

    // Validate locally against authoritative `SeatCommand` enum before sending over network!
    let _: SeatCommand = serde_json::from_value(val.clone()).map_err(|e| {
        let hint = val
            .get("type")
            .and_then(Value::as_str)
            .map(|t| format!("\n提示：运行 `sc-cli schema --cmd {t}` 查看完整参数格式与 JSON 示例"))
            .unwrap_or_default();
        format!("命令参数不符合 SeatCommand 规范: {e}{hint}")
    })?;

    Ok(val)
}

fn print_schema(specs: &[CommandSchemaSpec], seat_filter: Option<&str>, cmd_filter: Option<&str>, as_json: bool) -> Result<(), String> {
    let filtered: Vec<&CommandSchemaSpec> = specs
        .iter()
        .filter(|sp| {
            seat_filter
                .map(|sf| {
                    sp.seat.eq_ignore_ascii_case(sf)
                        || (sp.seat.eq_ignore_ascii_case("shared")
                            && (sf.eq_ignore_ascii_case("lord")
                                || sf.eq_ignore_ascii_case("corp")))
                })
                .unwrap_or(true)
        })
        .filter(|sp| cmd_filter.map(|cf| sp.command == cf).unwrap_or(true))
        .collect();

    if as_json {
        println!(
            "{}",
            serde_json::to_string_pretty(&filtered).map_err(|e| e.to_string())?
        );
        return Ok(());
    }

    println!("=== StarCompany V2 Unified Command Schema ({} commands) ===", filtered.len());
    for sp in filtered {
        println!(
            "\n[{} | {}] {} — {}",
            sp.seat, sp.category, sp.command, sp.summary
        );
        if sp.fields.is_empty() {
            println!("  fields: (none)");
        } else {
            for f in &sp.fields {
                println!(
                    "  - {} ({}{}): {}",
                    f.name,
                    f.ty,
                    if f.required { ", required" } else { ", optional" },
                    f.desc
                );
            }
        }
        println!("  example: {}", sp.example_json);
    }
    Ok(())
}

#[tokio::main]
async fn main() {
    if let Err(err) = run().await {
        eprintln!("error: {err}");
        std::process::exit(1);
    }
}

async fn run() -> Result<(), String> {
    let cli = Cli::parse();
    let sess_path = cli.session.clone().unwrap_or_else(default_session_path);
    let mut sess = load_session(&sess_path);
    let base_url = server_url_for(&cli, &sess);

    match &cli.command {
        Commands::Health => {
            let res = http::get_json(&base_url, "/api/health").await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&res).unwrap());
            } else {
                println!(
                    "OK | app={} | v2={} | cpu_threads={} | lua_rev={}",
                    res["app"].as_str().unwrap_or("StarCompany"),
                    res["v2_multiplayer"].as_bool().unwrap_or(false),
                    res["cpu_threads"].as_i64().unwrap_or(0),
                    res["lua_v2_revision"].as_i64().unwrap_or(1),
                );
            }
        }

        Commands::Schema { seat, cmd, offline } => {
            let fallback_specs = || {
                SeatCommand::schema_catalog_with_data(
                    sc_v2_data::types::CompiledV2Data::official_base_static(),
                )
            };
            let specs: Vec<CommandSchemaSpec> = if *offline {
                fallback_specs()
            } else {
                match http::get_json(&base_url, "/api/v2/schema").await {
                    Ok(v) => serde_json::from_value(v["commands"].clone())
                        .unwrap_or_else(|_| fallback_specs()),
                    Err(_) => fallback_specs(),
                }
            };
            print_schema(&specs, seat.as_deref(), cmd.as_deref(), cli.json)?;
        }

        Commands::Room { action } => match action {
            RoomCmd::List => {
                let res = http::post_json(&base_url, "/api/room.list", &json!({})).await?;
                if cli.json {
                    println!("{}", serde_json::to_string_pretty(&res).unwrap());
                } else {
                    let rooms = res["rooms"].as_array().cloned().unwrap_or_default();
                    println!("=== Active V2 Rooms ({}) ===", rooms.len());
                    for r in rooms {
                        println!(
                            "  {} | {} | {} (day {}) | seed={} | lord={}/{} corp={}/{}",
                            r["room_id"].as_str().unwrap_or("-"),
                            r["name"].as_str().unwrap_or("-"),
                            r["date"].as_str().unwrap_or("-"),
                            r["day"].as_i64().unwrap_or(0),
                            r["map_seed"].as_str().unwrap_or("-"),
                            if r["lord_connected"].as_bool().unwrap_or(false) { "UI" } else { "off" },
                            if r["lord_is_ai"].as_bool().unwrap_or(false) { "AI" } else { "human" },
                            if r["corp_connected"].as_bool().unwrap_or(false) { "UI" } else { "off" },
                            if r["corp_is_ai"].as_bool().unwrap_or(false) { "AI" } else { "human" },
                        );
                    }
                }
            }

            RoomCmd::Create {
                name,
                systems,
                empires,
                seed,
                role,
                lord_name,
                corp_name,
                lord_ai,
                corp_ai,
                tutorial,
                clock_mode,
            } => {
                let clean_role = if role.eq_ignore_ascii_case("corp") {
                    "corp"
                } else {
                    "lord"
                };
                let mut payload = json!({
                    "name": name,
                    "system_count": systems,
                    "empire_count": empires,
                    "lord_name": lord_name,
                    "corp_name": corp_name,
                    "lord_is_ai": lord_ai,
                    "corp_is_ai": corp_ai,
                    "lord_tutorial": tutorial,
                    "clock_mode": clock_mode,
                });
                if let Some(s) = seed {
                    payload["map_seed"] = json!(s);
                }
                let res = http::post_json(&base_url, "/api/room.create", &payload).await?;
                let room_id = res["room_id"].as_str().unwrap_or("").to_string();
                let lord_token = res["lord_token"].as_str().unwrap_or("").to_string();
                let corp_token = res["corp_token"].as_str().unwrap_or("").to_string();
                let active_token = if clean_role == "corp" {
                    corp_token.clone()
                } else {
                    lord_token.clone()
                };

                sess.server = Some(base_url.clone());
                sess.room_id = Some(room_id.clone());
                sess.role = Some(clean_role.to_string());
                sess.token = Some(active_token);
                sess.lord_token = Some(lord_token);
                sess.corp_token = Some(corp_token);
                save_session(&sess_path, &sess)?;

                let lord_url = format!("{}/?mode=v2&v2room={}&role=lord", base_url.trim_end_matches('/'), room_id);
                let corp_url = format!("{}/?mode=v2&v2room={}&role=corp", base_url.trim_end_matches('/'), room_id);

                if cli.json {
                    let mut out = res.clone();
                    out["active_role"] = json!(clean_role);
                    out["lord_ui_url"] = json!(lord_url);
                    out["corp_ui_url"] = json!(corp_url);
                    out["session_file"] = json!(sess_path.display().to_string());
                    println!("{}", serde_json::to_string_pretty(&out).unwrap());
                } else {
                    println!(
                        "CREATED room={room_id} seed={} active_role={clean_role}\n  Lord Web UI: {lord_url}\n  Corp Web UI: {corp_url}\n  Session saved: {}",
                        res["map_seed"].as_str().unwrap_or("-"),
                        sess_path.display()
                    );
                }
            }

            RoomCmd::Join {
                room_id,
                role,
                player_name,
                copilot,
            } => {
                do_join(
                    &base_url,
                    room_id,
                    role,
                    cli.token.as_deref(),
                    player_name.as_deref(),
                    *copilot,
                    &mut sess,
                    &sess_path,
                    cli.json,
                )
                .await?;
            }

            RoomCmd::Attach { room_id, role } => {
                do_join(
                    &base_url,
                    room_id,
                    role,
                    cli.token.as_deref(),
                    Some("sc-cli-copilot"),
                    true,
                    &mut sess,
                    &sess_path,
                    cli.json,
                )
                .await?;
            }
        },

        Commands::Use { role } => {
            let clean = role.trim().to_ascii_lowercase();
            if clean != "lord" && clean != "corp" {
                return Err("席位必须是 lord 或 corp".to_string());
            }
            let tok = if clean == "lord" {
                sess.lord_token.clone()
            } else {
                sess.corp_token.clone()
            }
            .ok_or_else(|| {
                format!("当前会话未保存 {clean} 席位令牌；请运行 `sc-cli room attach <room_id> --role {clean}`")
            })?;
            sess.role = Some(clean.clone());
            sess.token = Some(tok);
            save_session(&sess_path, &sess)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "room_id": sess.room_id,
                        "role": clean
                    }))
                    .unwrap()
                );
            } else {
                println!(
                    "SWITCHED active seat -> role={clean} room={}",
                    sess.room_id.as_deref().unwrap_or("-")
                );
            }
        }

        Commands::State { section } => {
            let auth = sess.resolve(
                cli.server.as_deref(),
                cli.room.as_deref(),
                cli.role.as_deref(),
                cli.token.as_deref(),
            )?;
            let snap = http::post_json(
                &auth.server,
                "/api/room.snapshot",
                &json!({ "room_id": auth.room_id, "token": auth.token }),
            )
            .await?;
            if cli.json {
                if section == "full" || section == "summary" {
                    println!("{}", serde_json::to_string_pretty(&snap).unwrap());
                } else {
                    let sub = match section.as_str() {
                        "map" | "galaxy" | "systems" => snap.pointer("/view/galaxy"),
                        "planets" => {
                            let pls: Vec<Value> = snap
                                .pointer("/view/galaxy/systems")
                                .and_then(Value::as_array)
                                .map(|arr| {
                                    arr.iter()
                                        .filter_map(|sy| sy.get("planets").and_then(Value::as_array))
                                        .flatten()
                                        .cloned()
                                        .collect()
                                })
                                .unwrap_or_default();
                            println!("{}", serde_json::to_string_pretty(&pls).unwrap());
                            return Ok(());
                        }
                        "court" => snap.pointer("/view/governance"),
                        "society" | "ideology" | "council" | "academy" => snap.pointer("/view/society"),
                        "fiscal" => snap.pointer("/view/fiscal"),
                        "markets" | "tariffs" => snap.pointer("/view/markets"),
                        "fleets" | "military" => snap.pointer("/view/military"),
                        "contracts" | "charter" => snap.pointer("/view/contracts"),
                        "corp" => snap.pointer("/view/corp"),
                        "diplomacy" => snap.pointer("/view/polities"),
                        "tutorial" => snap.pointer("/view/lord_tutorial"),
                        "logs" => snap.pointer("/view/recent_logs"),
                        _ => Some(&snap),
                    };
                    println!(
                        "{}",
                        serde_json::to_string_pretty(sub.unwrap_or(&snap)).unwrap()
                    );
                }
            } else {
                print!("{}", render::render_state(&snap, section));
            }
        }

        Commands::Cmd {
            command_type,
            args,
            raw_json,
            nonce,
        } => {
            let auth = sess.resolve(
                cli.server.as_deref(),
                cli.room.as_deref(),
                cli.role.as_deref(),
                cli.token.as_deref(),
            )?;
            let live_schema: Option<Vec<CommandSchemaSpec>> = if raw_json.is_none() {
                http::get_json(&auth.server, "/api/v2/schema")
                    .await
                    .ok()
                    .and_then(|v| serde_json::from_value(v["commands"].clone()).ok())
            } else {
                None
            };
            let cmd_val = build_seat_command(
                command_type.as_deref(),
                args,
                raw_json.as_deref(),
                live_schema.as_deref(),
            )?;
            let mut body = json!({
                "room_id": auth.room_id,
                "token": auth.token,
                "cmd": cmd_val,
            });
            if let Some(n) = nonce {
                body["nonce"] = json!(n);
            }
            let res = http::post_json(&auth.server, "/api/room.cmd", &body).await?;
            let ok = res.pointer("/receipt/ok").and_then(Value::as_bool).unwrap_or(false);
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&res).unwrap());
            } else {
                let msg = res.pointer("/receipt/message").and_then(Value::as_str).unwrap_or("");
                let seq = res.pointer("/receipt/server_seq").and_then(Value::as_i64).unwrap_or(0);
                println!(
                    "{} [seq={seq} {} day {} rev={}] {msg}",
                    if ok { "OK" } else { "REJECTED" },
                    res["date"].as_str().unwrap_or("-"),
                    res["day"].as_i64().unwrap_or(0),
                    res["rev"].as_i64().unwrap_or(0),
                );
            }
            if !ok {
                std::process::exit(2);
            }
        }

        Commands::Batch { file, stop_on_error } => {
            let auth = sess.resolve(
                cli.server.as_deref(),
                cli.room.as_deref(),
                cli.role.as_deref(),
                cli.token.as_deref(),
            )?;
            let lines: Vec<String> = if file == "-" {
                io::stdin()
                    .lock()
                    .lines()
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|e| format!("读取 stdin 失败: {e}"))?
            } else {
                std::fs::read_to_string(file)
                    .map_err(|e| format!("读取批处理文件失败 ({file}): {e}"))?
                    .lines()
                    .map(str::to_string)
                    .collect()
            };

            let mut results = Vec::new();
            for (idx, line) in lines.iter().enumerate() {
                let trimmed = line.trim();
                if trimmed.is_empty() || trimmed.starts_with('#') {
                    continue;
                }
                let item: Value = serde_json::from_str(trimmed)
                    .map_err(|e| format!("第 {} 行 JSON 解析失败: {e}", idx + 1))?;
                let res = if let Some(days) = item.get("step").and_then(Value::as_u64) {
                    let pause_first = item.get("pause").and_then(Value::as_bool).unwrap_or(true);
                    http::post_json(
                        &auth.server,
                        "/api/room.step",
                        &json!({
                            "room_id": auth.room_id,
                            "token": auth.token,
                            "days": days,
                            "pause_first": pause_first,
                        }),
                    )
                    .await?
                } else {
                    let cmd_val = item.get("cmd").cloned().unwrap_or(item);
                    let _: SeatCommand = serde_json::from_value(cmd_val.clone())
                        .map_err(|e| format!("第 {} 行 SeatCommand 无效: {e}", idx + 1))?;
                    http::post_json(
                        &auth.server,
                        "/api/room.cmd",
                        &json!({
                            "room_id": auth.room_id,
                            "token": auth.token,
                            "cmd": cmd_val,
                        }),
                    )
                    .await?
                };
                let ok = res
                    .pointer("/receipt/ok")
                    .and_then(Value::as_bool)
                    .or_else(|| res.get("ok").and_then(Value::as_bool))
                    .unwrap_or(false);
                if !cli.json {
                    let msg = res
                        .pointer("/receipt/message")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                        .unwrap_or_else(|| format!("stepped -> {} (day {})", res["date"].as_str().unwrap_or("-"), res["to_day"].as_i64().unwrap_or(0)));
                    println!("#{} {} {msg}", idx + 1, if ok { "OK" } else { "ERR" });
                }
                results.push(res);
                if *stop_on_error && !ok {
                    break;
                }
            }
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&results).unwrap());
            }
        }

        Commands::Step { days, pause } => {
            let auth = sess.resolve(
                cli.server.as_deref(),
                cli.room.as_deref(),
                cli.role.as_deref(),
                cli.token.as_deref(),
            )?;
            let res = http::post_json(
                &auth.server,
                "/api/room.step",
                &json!({
                    "room_id": auth.room_id,
                    "token": auth.token,
                    "days": days,
                    "pause_first": pause,
                }),
            )
            .await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&res).unwrap());
            } else {
                let events = res["events"].as_array().cloned().unwrap_or_default();
                println!(
                    "STEPPED day {} -> {} ({}) | events={}",
                    res["from_day"].as_i64().unwrap_or(0),
                    res["to_day"].as_i64().unwrap_or(0),
                    res["date"].as_str().unwrap_or("-"),
                    events.len()
                );
                for ev in events.iter().take(15) {
                    if let Some(txt) = ev.as_str() {
                        println!("  - {txt}");
                    }
                }
                if events.len() > 15 {
                    println!("  ... ({} more events; pass --json for all)", events.len() - 15);
                }
            }
        }

        Commands::Clock { action, speed } => {
            let auth = sess.resolve(
                cli.server.as_deref(),
                cli.room.as_deref(),
                cli.role.as_deref(),
                cli.token.as_deref(),
            )?;
            let paused = match action.trim().to_ascii_lowercase().as_str() {
                "pause" | "stop" => true,
                "play" | "resume" | "run" => false,
                other => return Err(format!("无效时钟动作 '{other}'，请用 pause 或 play")),
            };
            let res = http::post_json(
                &auth.server,
                "/api/room.clock",
                &json!({
                    "room_id": auth.room_id,
                    "token": auth.token,
                    "paused": paused,
                    "speed": speed,
                }),
            )
            .await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&res).unwrap());
            } else {
                let clk = &res["clock"];
                println!(
                    "CLOCK paused={} speed={}x | lord_want_paused={} corp_want_paused={}",
                    clk["paused"].as_bool().unwrap_or(true),
                    clk["effective_speed"].as_i64().unwrap_or(1),
                    clk["lord_want_paused"].as_bool().unwrap_or(true),
                    clk["corp_want_paused"].as_bool().unwrap_or(true),
                );
            }
        }

        Commands::Ai { mode, partner } => {
            let auth = sess.resolve(
                cli.server.as_deref(),
                cli.room.as_deref(),
                cli.role.as_deref(),
                cli.token.as_deref(),
            )?;
            let enabled = match mode.trim().to_ascii_lowercase().as_str() {
                "on" | "true" | "1" => true,
                "off" | "false" | "0" => false,
                other => return Err(format!("无效开关 '{other}'，请用 on 或 off")),
            };
            let res = http::post_json(
                &auth.server,
                "/api/room.toggle_ai",
                &json!({
                    "room_id": auth.room_id,
                    "token": auth.token,
                    "enabled": enabled,
                    "target": if *partner { "partner" } else { "self" },
                }),
            )
            .await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&res).unwrap());
            } else {
                let clk = &res["clock"];
                println!(
                    "AI UPDATED | lord_is_ai={} corp_is_ai={}",
                    clk["lord_is_ai"].as_bool().unwrap_or(false),
                    clk["corp_is_ai"].as_bool().unwrap_or(false),
                );
            }
        }

        Commands::LuaReload => {
            let res = http::post_json(&base_url, "/api/room.reload_lua", &json!({})).await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&res).unwrap());
            } else {
                println!(
                    "DATA/LUA RELOADED -> r{}",
                    res["lua_revision"].as_i64().unwrap_or(1)
                );
            }
        }

        Commands::Catalog => {
            let res = http::get_json(&base_url, "/api/v2/catalog").await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&res).unwrap());
            } else {
                println!(
                    "CATALOG | rev=r{} bundle={} lut_bytes={} bake_us={} events={} luts_1d={}",
                    res["lua_revision"].as_u64().unwrap_or(1),
                    res["bundle_hash"].as_str().unwrap_or("-"),
                    res["lut_memory_bytes"].as_u64().unwrap_or(0),
                    res["lut_bake_us"].as_u64().unwrap_or(0),
                    res["narrative_events_count"].as_u64().unwrap_or(0),
                    res["luts_1d_count"].as_u64().unwrap_or(0),
                );
            }
        }

        Commands::ModCheck {
            data_dir,
            scripts_dir,
            mods,
        } => {
            let compiled =
                sc_v2_data::types::CompiledV2Data::load_from_dirs(data_dir, scripts_dir, mods)
                    .map_err(|e| format!("Layer-1 JSON/Mod 校验失败: {e}"))?;
            let luts = sc_v2_lua::host::V2LuaRuntime::dry_run_validate(compiled.clone())
                .map_err(|e| format!("Layer-2 Lua/LUT 校验失败: {e}"))?;
            if cli.json {
                let mut out = compiled.catalog_summary_json();
                if let Some(obj) = out.as_object_mut() {
                    obj.insert("ok".to_string(), json!(true));
                    obj.insert("lut_memory_bytes".to_string(), json!(luts.memory_bytes()));
                    obj.insert("lut_bake_us".to_string(), json!(luts.bake_us));
                }
                println!("{}", serde_json::to_string_pretty(&out).unwrap());
            } else {
                println!(
                    "MOD-CHECK OK | mods={:?} bundle={} lut_bytes={} bake_us={} (<= 3000us target)",
                    compiled.mod_stack,
                    &compiled.bundle_hash[..16],
                    luts.memory_bytes(),
                    luts.bake_us,
                );
            }
        }

        Commands::Rollback => {
            let auth = sess.resolve(
                cli.server.as_deref(),
                cli.room.as_deref(),
                cli.role.as_deref(),
                cli.token.as_deref(),
            )?;
            let res = http::post_json(
                &auth.server,
                "/api/room.rollback",
                &json!({ "room_id": auth.room_id, "token": auth.token }),
            )
            .await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&res).unwrap());
            } else {
                println!("ROLLBACK: {}", res["message"].as_str().unwrap_or("ok"));
            }
        }

        Commands::BlueprintPreview {
            hull,
            thruster,
            armor,
            weapon,
            automation,
            process,
            slots,
            auto_preset,
        } => {
            let auth_opt = sess
                .resolve(
                    cli.server.as_deref(),
                    cli.room.as_deref(),
                    cli.role.as_deref(),
                    cli.token.as_deref(),
                )
                .ok();
            let slots_val = match slots {
                Some(raw) => Some(
                    serde_json::from_str::<Value>(raw)
                        .map_err(|e| format!("--slots JSON 解析失败: {e}"))?,
                ),
                None => None,
            };
            let res = http::post_json(
                &base_url,
                "/api/v2/blueprint.preview",
                &json!({
                    "room_id": auth_opt.as_ref().map(|a| a.room_id.as_str()),
                    "token": auth_opt.as_ref().map(|a| a.token.as_str()),
                    "hull_class": hull,
                    "thruster_tier": thruster,
                    "armor_tier": armor,
                    "weapon_tier": weapon,
                    "automation_tier": automation,
                    "process_id": process,
                    "slots": slots_val,
                    "auto_preset": auto_preset,
                }),
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&res).unwrap());
        }

        Commands::ComponentPreview {
            category,
            subtype,
            material,
            process,
            intensity_bp,
            tuning_bp,
        } => {
            let auth_opt = sess
                .resolve(
                    cli.server.as_deref(),
                    cli.room.as_deref(),
                    cli.role.as_deref(),
                    cli.token.as_deref(),
                )
                .ok();
            let res = http::post_json(
                &base_url,
                "/api/v2/component.preview",
                &json!({
                    "room_id": auth_opt.as_ref().map(|a| a.room_id.as_str()),
                    "token": auth_opt.as_ref().map(|a| a.token.as_str()),
                    "category": category,
                    "subtype": subtype,
                    "material_family": material,
                    "process_id": process,
                    "intensity_bp": intensity_bp,
                    "tuning_bp": tuning_bp,
                }),
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&res).unwrap());
        }

        Commands::OrderQuote {
            blueprint,
            contract,
            deployment,
            channel,
        } => {
            let auth = sess.resolve(
                cli.server.as_deref(),
                cli.room.as_deref(),
                cli.role.as_deref(),
                cli.token.as_deref(),
            )?;
            let res = http::post_json(
                &auth.server,
                "/api/v2/order.quote",
                &json!({
                    "room_id": auth.room_id,
                    "token": auth.token,
                    "blueprint_id": blueprint,
                    "contract_id": contract,
                    "deployment_mode": deployment,
                    "channel": channel,
                }),
            )
            .await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&res).unwrap());
            } else {
                println!(
                    "=== 造船成本 {} ({}) | scale={} ===",
                    res["blueprint_name"].as_str().unwrap_or(blueprint),
                    res["hull_class"].as_str().unwrap_or("-"),
                    res["yard_scale"].as_str().unwrap_or("-"),
                );
                println!(
                    "  {} affordable={} | 造船全款={:.3} (materials={:.3} + workshop/oem={:.3}, net_tariff={:+.3}, concession_saved={:.3}) | avail={:.3}",
                    if res["can_stage"] == true {
                        "可建造，自动锁价备料，分批到货，齐料开工"
                    } else if res["valid"] == true {
                        "可建造，自动采购"
                    } else {
                        "暂时无法建造"
                    },
                    res["affordable"].as_bool().unwrap_or(false),
                    res["grand_total_cash_due"].as_f64().unwrap_or(0.0),
                    res["materials_total"].as_f64().unwrap_or(0.0),
                    res["components_oem_surcharge"].as_f64().unwrap_or(0.0),
                    res["tariff_net_total"].as_f64().unwrap_or(0.0),
                    res["concession_savings"].as_f64().unwrap_or(0.0),
                    res["corp_cash_available"].as_f64().unwrap_or(0.0),
                );
                println!(
                    "  齐料后工期 workshop_wait={}d + assembly={}d = total {}d | bottleneck={} | series_idx={} learning={}bp",
                    res["workshop_wait_days"].as_i64().unwrap_or(0),
                    res["assembly_days"].as_i64().unwrap_or(0),
                    res["estimated_build_days"].as_i64().unwrap_or(0),
                    res["bottleneck_workshop_id"].as_str().unwrap_or("none"),
                    res["series_index"].as_i64().unwrap_or(0),
                    res["series_learning_bp"].as_i64().unwrap_or(10_000),
                );
                if let Some(errs) = res["errors"].as_array().filter(|a| !a.is_empty()) {
                    for e in errs {
                        println!("  [{}] {}", if res["can_stage"] == true { "待料" } else { "ERR" }, e.as_str().unwrap_or("-"));
                    }
                }
                if let Some(clines) = res["component_lines"].as_array() {
                    println!("  Components ({}):", clines.len());
                    for l in clines {
                        println!(
                            "    {:<20} shop={:<16} x{} src={:<23} surcharge={:.1} labor={}h wait={}d",
                            l["component_id"].as_str().unwrap_or("-"),
                            l["workshop_id"].as_str().unwrap_or("-"),
                            l["quantity"].as_i64().unwrap_or(1),
                            l["source_kind"].as_str().unwrap_or("-"),
                            l["subtotal_surcharge"].as_f64().unwrap_or(0.0),
                            l["workshop_labor_hours"].as_i64().unwrap_or(0),
                            l["queue_wait_days"].as_i64().unwrap_or(0),
                        );
                    }
                }
                if let Some(mlines) = res["material_lines"].as_array() {
                    println!("  原料价格与用量 ({}):", mlines.len());
                    for l in mlines {
                        println!(
                            "    {:<16} req={:.3} credit={:.3} order={:.3} unit={:.3} sub={:.3} ({})",
                            l["resource_id"].as_str().unwrap_or("-"),
                            l["required_qty"].as_f64().unwrap_or(0.0),
                            l["concession_credit_qty"].as_f64().unwrap_or(0.0),
                            l["order_qty"].as_f64().unwrap_or(0.0),
                            l["unit_price"].as_f64().unwrap_or(0.0),
                            l["subtotal"].as_f64().unwrap_or(0.0),
                            l["note"].as_str().unwrap_or(""),
                        );
                    }
                }
            }
        }

        Commands::SocietyPreview {
            cmd_json,
            horizon_months,
        } => {
            let auth = sess.resolve(
                cli.server.as_deref(),
                cli.room.as_deref(),
                cli.role.as_deref(),
                cli.token.as_deref(),
            )?;
            let cmd_val: Value = serde_json::from_str(cmd_json)
                .map_err(|e| format!("无法解析 --cmd-json: {e}"))?;
            let res = http::post_json(
                &auth.server,
                "/api/v2/society.preview",
                &json!({
                    "room_id": auth.room_id,
                    "token": auth.token,
                    "cmd": cmd_val,
                    "horizon_months": horizon_months,
                }),
            )
            .await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&res).unwrap());
            } else if let Some(card) = res.get("card") {
                println!("=== 社会科学院诊断预演 ===");
                println!("  标题: {}", card["headline_zh"].as_str().unwrap_or("-"));
                println!("  🟢 {}", card["green_zh"].as_str().unwrap_or("-"));
                println!("  🔴 {}", card["red_zh"].as_str().unwrap_or("-"));
                println!("  🟠 {}", card["amber_zh"].as_str().unwrap_or("-"));
                println!("  ⚪ {}", card["white_zh"].as_str().unwrap_or("-"));
                if let Some(band) = res["compact_acceptance_band_zh"].as_str() {
                    println!("  📜 契约区间: {band}");
                }
            } else {
                println!("{}", serde_json::to_string_pretty(&res).unwrap());
            }
        }

        Commands::Watch { max_events } => {
            let auth = sess.resolve(
                cli.server.as_deref(),
                cli.room.as_deref(),
                cli.role.as_deref(),
                cli.token.as_deref(),
            )?;
            let ws_url = http::to_ws_url(&auth.server, &format!("/ws/rooms/{}", auth.room_id))?;
            let (mut ws, _) = tokio_tungstenite::connect_async(&ws_url)
                .await
                .map_err(|e| format!("连接 WebSocket 失败 ({ws_url}): {e}"))?;

            // Connect as observer so watching never steals human seat or triggers TimedLease timers!
            let hello = json!({
                "type": "hello",
                "token": auth.token,
                "last_rev": null,
                "observer": true,
            });
            ws.send(WsMessage::Text(hello.to_string().into()))
                .await
                .map_err(|e| format!("发送 Hello 失败: {e}"))?;

            let mut count = 0usize;
            while let Some(frame) = ws.next().await {
                let msg = frame.map_err(|e| format!("WebSocket 读取失败: {e}"))?;
                let WsMessage::Text(txt) = msg else {
                    if matches!(msg, WsMessage::Close(_)) {
                        break;
                    }
                    continue;
                };
                if cli.json {
                    println!("{txt}");
                } else if let Ok(v) = serde_json::from_str::<Value>(txt.as_str()) {
                    let kind = v["type"].as_str().unwrap_or("frame");
                    match kind {
                        "snapshot" => println!(
                            "[SNAPSHOT] rev={} {} (day {}) paused={}",
                            v["rev"].as_i64().unwrap_or(0),
                            v["date"].as_str().unwrap_or("-"),
                            v["day"].as_i64().unwrap_or(0),
                            v["clock"]["paused"].as_bool().unwrap_or(true),
                        ),
                        "patch" => {
                            let dirty: Vec<&str> = v["dirty_sections"]
                                .as_array()
                                .map(|a| a.iter().filter_map(Value::as_str).collect())
                                .unwrap_or_default();
                            let evs: Vec<&str> = v["events"]
                                .as_array()
                                .map(|a| a.iter().filter_map(Value::as_str).collect())
                                .unwrap_or_default();
                            println!(
                                "[PATCH] rev {}->{} {} (day {}) dirty=[{}] events={}",
                                v["base_rev"].as_i64().unwrap_or(0),
                                v["to_rev"].as_i64().unwrap_or(0),
                                v["date"].as_str().unwrap_or("-"),
                                v["day"].as_i64().unwrap_or(0),
                                dirty.join(","),
                                evs.len(),
                            );
                            for e in evs {
                                println!("  * {e}");
                            }
                        }
                        "clock_state" => println!(
                            "[CLOCK] paused={} speed={}x lord_ui={} corp_ui={}",
                            v["clock"]["paused"].as_bool().unwrap_or(true),
                            v["clock"]["effective_speed"].as_i64().unwrap_or(1),
                            v["clock"]["lord_connected"].as_bool().unwrap_or(false),
                            v["clock"]["corp_connected"].as_bool().unwrap_or(false),
                        ),
                        _ => println!("[{kind}] {txt}"),
                    }
                }
                count += 1;
                if let Some(max) = max_events {
                    if count >= *max {
                        break;
                    }
                }
            }
        }
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn do_join(
    base_url: &str,
    room_id: &str,
    role: &str,
    token_override: Option<&str>,
    player_name: Option<&str>,
    copilot: bool,
    sess: &mut CliSession,
    sess_path: &PathBuf,
    as_json: bool,
) -> Result<(), String> {
    let clean_role = role.trim().to_ascii_lowercase();
    let mut body = json!({
        "room_id": room_id,
        "role": clean_role,
        "copilot": copilot,
    });
    if let Some(t) = token_override {
        body["token"] = json!(t);
    }
    if let Some(p) = player_name {
        body["player_name"] = json!(p);
    }
    let res = http::post_json(base_url, "/api/room.join", &body).await?;
    let tok = res["token"].as_str().unwrap_or("").to_string();

    sess.server = Some(base_url.to_string());
    sess.room_id = Some(room_id.to_string());
    sess.role = Some(clean_role.clone());
    sess.token = Some(tok.clone());
    if clean_role == "lord" {
        sess.lord_token = Some(tok);
    } else if clean_role == "corp" {
        sess.corp_token = Some(tok);
    }
    save_session(sess_path, sess)?;

    let ui_url = format!(
        "{}/?mode=v2&v2room={}&role={}",
        base_url.trim_end_matches('/'),
        room_id,
        clean_role
    );
    if as_json {
        let mut out = res.clone();
        out["ui_url"] = json!(ui_url);
        out["session_file"] = json!(sess_path.display().to_string());
        println!("{}", serde_json::to_string_pretty(&out).unwrap());
    } else {
        println!(
            "ATTACHED room={room_id} role={clean_role} copilot={copilot}\n  Web UI (live synced): {ui_url}\n  Session saved: {}",
            sess_path.display()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kv_parser_builds_valid_seat_commands_for_all_field_types() {
        let cmd = build_seat_command(
            Some("set_planet_tax"),
            &[
                "planet_id=pl_0".into(),
                "use_empire_default=false".into(),
                "poll_tax_tier=low".into(),
                "industry_tax_bp=2000".into(),
                "consumption_tax_goods=food,luxury_goods".into(),
            ],
            None,
            None,
        )
        .unwrap();
        let parsed: SeatCommand = serde_json::from_value(cmd).unwrap();
        assert_eq!(parsed.kind_name(), "set_planet_tax");

        let fine = build_seat_command(
            Some("set_commodity_tariff_fine"),
            &[
                "resource_id=rare_gas".into(),
                "import_bp=-1000".into(),
                "export_bp=2000".into(),
                "import_embargo=true".into(),
                "export_embargo=false".into(),
            ],
            None,
            None,
        )
        .unwrap();
        let parsed_fine: SeatCommand = serde_json::from_value(fine).unwrap();
        assert_eq!(parsed_fine.kind_name(), "set_commodity_tariff_fine");

        let demolish = build_seat_command(
            Some("demolish_planet_structure"),
            &[
                "planet_id=pl_0".into(),
                r#"target={"kind":"building","building":"alloy_foundry"}"#.into(),
            ],
            None,
            None,
        )
        .unwrap();
        let parsed_dem: SeatCommand = serde_json::from_value(demolish).unwrap();
        assert_eq!(parsed_dem.kind_name(), "demolish_planet_structure");

        let custom = build_seat_command(
            Some("grant_civilian_festival_bounty"),
            &["amount_cr=120".into()],
            None,
            None,
        )
        .unwrap();
        let parsed_custom: SeatCommand = serde_json::from_value(custom).unwrap();
        assert_eq!(parsed_custom.kind_name(), "custom_action");
    }
}
