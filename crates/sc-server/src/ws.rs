//! Axum WebSocket Authoritative Multiplayer Room Handler (`GET /ws/rooms/{room_id}`).
//!
//! Security & protocol invariants:
//! - Strict `Origin` validation (localhost / 127.0.0.1 / [::1] / tauri.localhost / missing Origin).
//! - First-frame authentication ONLY (`ClientWsMsg::Hello { token, last_rev }`): no `?token=` in URLs.
//! - Seat & session identity resolved exclusively server-side by `RoomManager`.
//! - Guaranteed RAII disconnect cleanup notifying `RoomActor` for pause / `TimedLease` AI takeover.

use std::sync::Arc;
use std::time::Duration;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::Path;
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use sc_core::v2::types::{Seat, SeatCommand};
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, oneshot};

use crate::room::{RoomHandle, RoomManager, RoomMsg, ServerWsMsg};

const HELLO_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientWsMsg {
    Hello {
        token: String,
        #[serde(default)]
        last_rev: Option<u64>,
        /// When true (`sc-cli watch`), subscribe to live seat updates without counting
        /// as an interactive seat controller or blocking browser join/TimedLease timers.
        #[serde(default)]
        observer: bool,
    },
    Cmd {
        nonce: u64,
        #[serde(default)]
        target_day: Option<u64>,
        cmd: SeatCommand,
    },
    ClockVote {
        paused: bool,
        speed: u8,
    },
    RequestSnapshot,
    ToggleAi {
        enabled: bool,
    },
    TogglePartnerAi {
        enabled: bool,
    },
    ReloadLua,
    StepDays {
        days: u32,
    },
    Ping {
        #[serde(default)]
        ts: u64,
    },
}

#[derive(Debug, Clone, Default)]
pub struct OriginPolicy {
    /// When true, also allow RFC1918 private LAN IPs (`10.*`, `172.16-31.*`, `192.168.*`),
    /// CGNAT/Tailscale (`100.64-127.*`), and `*.local` mDNS hostnames for cross-machine LAN play.
    pub allow_lan: bool,
    /// Additional explicitly trusted origins (normalized lowercase, e.g. `http://game.example.com:8765`).
    pub extra_origins: Vec<String>,
}

fn is_private_lan_host(host: &str) -> bool {
    if let Ok(ip) = host.parse::<std::net::Ipv4Addr>() {
        let [a, b, _, _] = ip.octets();
        return a == 10
            || (a == 172 && (16..=31).contains(&b))
            || (a == 192 && b == 168)
            || (a == 100 && (64..=127).contains(&b));
    }
    if let Some(stem) = host.strip_suffix(".local") {
        return !stem.is_empty()
            && !stem.contains('.')
            && stem
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-');
    }
    false
}

/// Validate the HTTP `Origin` header for WebSocket upgrades with strict localhost-only policy.
///
/// Allows:
/// - Missing `Origin` header (local native desktop / CLI / automated test clients),
/// - `http://` / `https://` / `tauri://` origins whose exact host is `localhost`,
///   `127.0.0.1`, `[::1]`, or `tauri.localhost` (with optional valid numeric port).
///
/// Rejects all cross-origin / lookalike hosts such as `http://localhost.evil.com`.
#[cfg(test)]
pub fn is_allowed_origin(origin: Option<&str>) -> bool {
    is_allowed_origin_with_policy(origin, &OriginPolicy::default())
}

/// Validate the HTTP `Origin` header under a configurable `OriginPolicy` (supports LAN & allowlist).
pub fn is_allowed_origin_with_policy(origin: Option<&str>, policy: &OriginPolicy) -> bool {
    let Some(raw) = origin else {
        return true;
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return false;
    }

    let lower = trimmed.to_ascii_lowercase();
    let normalized = lower.trim_end_matches('/');
    if policy
        .extra_origins
        .iter()
        .any(|allowed| allowed.trim().trim_end_matches('/').eq_ignore_ascii_case(normalized))
    {
        return true;
    }

    let rest = if let Some(r) = lower.strip_prefix("http://") {
        r
    } else if let Some(r) = lower.strip_prefix("https://") {
        r
    } else if let Some(r) = lower.strip_prefix("tauri://") {
        r
    } else {
        return false;
    };

    // Disallow credentials (`user@host`) or paths/queries in Origin authority.
    let authority = rest.trim_end_matches('/');
    if authority.is_empty()
        || authority.contains('/')
        || authority.contains('@')
        || authority.contains('?')
        || authority.contains('#')
    {
        return false;
    }

    let (host, port_opt) = if let Some(after_bracket) = authority.strip_prefix('[') {
        let Some(end_bracket) = after_bracket.find(']') else {
            return false;
        };
        let ipv6 = &authority[..=end_bracket + 1];
        let tail = &after_bracket[end_bracket + 1..];
        if tail.is_empty() {
            (ipv6, None)
        } else if let Some(port) = tail.strip_prefix(':') {
            (ipv6, Some(port))
        } else {
            return false;
        }
    } else if let Some((h, p)) = authority.split_once(':') {
        (h, Some(p))
    } else {
        (authority, None)
    };

    if let Some(port) = port_opt {
        if port.is_empty() || port.parse::<u16>().is_err() {
            return false;
        }
    }

    if matches!(host, "localhost" | "127.0.0.1" | "[::1]" | "tauri.localhost") {
        return true;
    }

    policy.allow_lan && is_private_lan_host(host)
}

/// Axum `GET /ws/rooms/{room_id}` upgrade handler.
pub async fn ws_room_handler(
    Path(room_id): Path<String>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
    rooms: Arc<RoomManager>,
    origin_policy: Arc<OriginPolicy>,
) -> Response {
    let origin = match headers.get(header::ORIGIN) {
        None => None,
        Some(val) => match val.to_str() {
            Ok(s) => Some(s),
            Err(_) => {
                return (StatusCode::FORBIDDEN, "Invalid Origin header").into_response();
            }
        },
    };

    if !is_allowed_origin_with_policy(origin, &origin_policy) {
        return (StatusCode::FORBIDDEN, "Untrusted WebSocket Origin").into_response();
    }

    if !rooms.room_exists(&room_id) {
        return (StatusCode::NOT_FOUND, format!("Room not found: {room_id}")).into_response();
    }

    ws.on_upgrade(move |socket| handle_ws_session(socket, room_id, rooms))
        .into_response()
}

struct DisconnectGuard {
    handle: RoomHandle,
    seat: Seat,
    session_id: String,
}

impl Drop for DisconnectGuard {
    fn drop(&mut self) {
        let _ = self.handle.send(RoomMsg::Unsubscribe {
            seat: self.seat.clone(),
            session_id: self.session_id.clone(),
        });
    }
}

async fn send_server_msg(socket: &mut WebSocket, msg: &ServerWsMsg) -> bool {
    let Ok(payload) = serde_json::to_string(msg) else {
        return false;
    };
    socket.send(Message::Text(payload.into())).await.is_ok()
}

async fn reject_and_close(socket: &mut WebSocket, code: &str, message: impl Into<String>) {
    let err_msg = ServerWsMsg::Error {
        code: code.to_string(),
        message: message.into(),
    };
    let _ = send_server_msg(socket, &err_msg).await;
    let _ = socket.send(Message::Close(None)).await;
}

/// Wait for the mandatory first-frame `ClientWsMsg::Hello { token, last_rev, observer }`.
async fn read_hello_frame(
    socket: &mut WebSocket,
) -> Result<(String, Option<u64>, bool), (&'static str, String)> {
    let deadline = tokio::time::Instant::now() + HELLO_TIMEOUT;
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return Err(("AUTH_TIMEOUT", "首帧认证超时，请在 10 秒内发送 Hello 令牌".into()));
        }
        let next = match tokio::time::timeout(remaining, socket.recv()).await {
            Ok(Some(Ok(msg))) => msg,
            Ok(Some(Err(err))) => {
                return Err(("WS_ERROR", format!("读取首帧失败: {err}")));
            }
            Ok(None) => {
                return Err(("CLOSED", "连接在认证前关闭".into()));
            }
            Err(_) => {
                return Err(("AUTH_TIMEOUT", "首帧认证超时，请在 10 秒内发送 Hello 令牌".into()));
            }
        };

        match next {
            Message::Ping(payload) => {
                let _ = socket.send(Message::Pong(payload)).await;
            }
            Message::Pong(_) => {}
            Message::Close(_) => {
                return Err(("CLOSED", "客户端关闭连接".into()));
            }
            Message::Binary(_) => {
                return Err(("AUTH_PROTOCOL", "首帧必须为 JSON 文本 Hello 消息".into()));
            }
            Message::Text(text) => {
                let parsed: ClientWsMsg = serde_json::from_str(text.as_str()).map_err(|e| {
                    ("BAD_HELLO_JSON", format!("首帧 Hello JSON 解析失败: {e}"))
                })?;
                return match parsed {
                    ClientWsMsg::Hello {
                        token,
                        last_rev,
                        observer,
                    } => Ok((token, last_rev, observer)),
                    _ => Err((
                        "AUTH_REQUIRED",
                        "首帧必须为 type=\"hello\" 认证消息".into(),
                    )),
                };
            }
        }
    }
}

async fn handle_ws_session(mut socket: WebSocket, room_id: String, rooms: Arc<RoomManager>) {
    // 1. First-frame authentication (strictly no token in query string).
    let (token, _last_rev, observer) = match read_hello_frame(&mut socket).await {
        Ok(v) => v,
        Err((code, msg)) => {
            reject_and_close(&mut socket, code, msg).await;
            return;
        }
    };

    let Some(auth) = rooms.resolve_token(&room_id, &token) else {
        reject_and_close(&mut socket, "AUTH_FAILED", "无效的房间或席位访问令牌").await;
        return;
    };

    // 2. Register subscriber with dedicated RoomActor OS thread & receive initial Snapshot.
    let (out_tx, mut out_rx) = mpsc::unbounded_channel::<ServerWsMsg>();
    let (snap_tx, snap_rx) = oneshot::channel::<ServerWsMsg>();
    if let Err(err) = auth.handle.send(RoomMsg::Subscribe {
        seat: auth.seat.clone(),
        session_id: auth.session_id.clone(),
        observer,
        tx: out_tx,
        reply: snap_tx,
    }) {
        reject_and_close(&mut socket, "ROOM_UNAVAILABLE", err).await;
        return;
    }

    // RAII guard ensures `Unsubscribe` always fires on exit/cancellation.
    let _disconnect_guard = DisconnectGuard {
        handle: auth.handle.clone(),
        seat: auth.seat.clone(),
        session_id: auth.session_id.clone(),
    };

    let initial_snapshot = match snap_rx.await {
        Ok(msg) => msg,
        Err(_) => {
            reject_and_close(&mut socket, "ROOM_CLOSED", "房间线程未返回初始快照").await;
            return;
        }
    };

    if !send_server_msg(&mut socket, &initial_snapshot).await {
        return;
    }

    // 3. Bidirectional select loop between outgoing room updates and incoming client frames.
    loop {
        tokio::select! {
            maybe_out = out_rx.recv() => {
                match maybe_out {
                    Some(server_msg) => {
                        if !send_server_msg(&mut socket, &server_msg).await {
                            break;
                        }
                    }
                    None => {
                        let _ = socket.send(Message::Close(None)).await;
                        break;
                    }
                }
            }

            maybe_in = socket.recv() => {
                let frame = match maybe_in {
                    Some(Ok(f)) => f,
                    Some(Err(_)) | None => break,
                };

                match frame {
                    Message::Close(_) => break,
                    Message::Ping(payload) => {
                        if socket.send(Message::Pong(payload)).await.is_err() {
                            break;
                        }
                    }
                    Message::Pong(_) => {}
                    Message::Binary(_) => {
                        let err = ServerWsMsg::Error {
                            code: "UNSUPPORTED_FRAME".to_string(),
                            message: "仅支持 UTF-8 JSON 文本帧".to_string(),
                        };
                        if !send_server_msg(&mut socket, &err).await {
                            break;
                        }
                    }
                    Message::Text(text) => {
                        let parsed = match serde_json::from_str::<ClientWsMsg>(text.as_str()) {
                            Ok(m) => m,
                            Err(e) => {
                                let err = ServerWsMsg::Error {
                                    code: "BAD_JSON".to_string(),
                                    message: format!("无法解析客户端消息: {e}"),
                                };
                                if !send_server_msg(&mut socket, &err).await {
                                    break;
                                }
                                continue;
                            }
                        };

                        match parsed {
                            ClientWsMsg::Hello { .. } => {
                                let err = ServerWsMsg::Error {
                                    code: "ALREADY_AUTHENTICATED".to_string(),
                                    message: "已完成首帧认证，请勿重复发送 Hello".to_string(),
                                };
                                if !send_server_msg(&mut socket, &err).await {
                                    break;
                                }
                            }
                            ClientWsMsg::Cmd {
                                nonce,
                                target_day,
                                cmd,
                            } => {
                                if let Err(e) = auth.handle.send(RoomMsg::SubmitCmd {
                                    session_id: auth.session_id.clone(),
                                    seat: auth.seat.clone(),
                                    nonce,
                                    target_day,
                                    cmd,
                                }) {
                                    let _ = send_server_msg(
                                        &mut socket,
                                        &ServerWsMsg::Error {
                                            code: "ROOM_CLOSED".to_string(),
                                            message: e,
                                        },
                                    )
                                    .await;
                                    break;
                                }
                            }
                            ClientWsMsg::ClockVote { paused, speed } => {
                                if auth
                                    .handle
                                    .send(RoomMsg::ClockVote {
                                        seat: auth.seat.clone(),
                                        paused,
                                        speed,
                                    })
                                    .is_err()
                                {
                                    break;
                                }
                            }
                            ClientWsMsg::RequestSnapshot => {
                                if auth
                                    .handle
                                    .send(RoomMsg::RequestSnapshot {
                                        seat: auth.seat.clone(),
                                        session_id: auth.session_id.clone(),
                                    })
                                    .is_err()
                                {
                                    break;
                                }
                            }
                            ClientWsMsg::ToggleAi { enabled } => {
                                if auth
                                    .handle
                                    .send(RoomMsg::ToggleAi {
                                        target_seat: auth.seat.clone(),
                                        enabled,
                                        reason: "ws_toggle_self_ai".to_string(),
                                    })
                                    .is_err()
                                {
                                    break;
                                }
                            }
                            ClientWsMsg::TogglePartnerAi { enabled } => {
                                if auth
                                    .handle
                                    .send(RoomMsg::ToggleAi {
                                        target_seat: auth.partner_seat.clone(),
                                        enabled,
                                        reason: "ws_toggle_partner_ai".to_string(),
                                    })
                                    .is_err()
                                {
                                    break;
                                }
                            }
                            ClientWsMsg::ReloadLua => {
                                let rooms_clone = Arc::clone(&rooms);
                                let reload_res = tokio::task::spawn_blocking(move || {
                                    rooms_clone.reload_lua_all()
                                })
                                .await;
                                let err_opt = match reload_res {
                                    Ok(Ok(_rev)) => None,
                                    Ok(Err(err)) => Some(err),
                                    Err(join_err) => {
                                        Some(format!("Lua 热重载任务异常中止: {join_err}"))
                                    }
                                };
                                if let Some(err) = err_opt {
                                    let msg = ServerWsMsg::Error {
                                        code: "LUA_RELOAD_FAILED".to_string(),
                                        message: err,
                                    };
                                    if !send_server_msg(&mut socket, &msg).await {
                                        break;
                                    }
                                }
                            }
                            ClientWsMsg::StepDays { days } => {
                                if auth
                                    .handle
                                    .send(RoomMsg::StepDays {
                                        session_id: auth.session_id.clone(),
                                        seat: auth.seat.clone(),
                                        days,
                                    })
                                    .is_err()
                                {
                                    break;
                                }
                            }
                            ClientWsMsg::Ping { ts } => {
                                if !send_server_msg(&mut socket, &ServerWsMsg::Pong { ts }).await {
                                    break;
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_validation_accepts_local_and_rejects_untrusted() {
        assert!(is_allowed_origin(None));
        assert!(is_allowed_origin(Some("http://localhost")));
        assert!(is_allowed_origin(Some("http://localhost:8765")));
        assert!(is_allowed_origin(Some("https://localhost:5173")));
        assert!(is_allowed_origin(Some("http://127.0.0.1")));
        assert!(is_allowed_origin(Some("http://127.0.0.1:8765")));
        assert!(is_allowed_origin(Some("https://127.0.0.1:443")));
        assert!(is_allowed_origin(Some("http://[::1]:8765")));
        assert!(is_allowed_origin(Some("http://[::1]")));
        assert!(is_allowed_origin(Some("tauri://localhost")));
        assert!(is_allowed_origin(Some("https://tauri.localhost")));

        assert!(!is_allowed_origin(Some("")));
        assert!(!is_allowed_origin(Some("https://evil.com")));
        assert!(!is_allowed_origin(Some("http://localhost.evil.com")));
        assert!(!is_allowed_origin(Some("http://127.0.0.1.evil.com:8765")));
        assert!(!is_allowed_origin(Some("http://user@localhost:8765")));
        assert!(!is_allowed_origin(Some("http://localhost:99999")));
        assert!(!is_allowed_origin(Some("http://localhost/path")));
        assert!(!is_allowed_origin(Some("ftp://localhost:8765")));
        assert!(!is_allowed_origin(Some("null")));
        // Strict default policy rejects LAN IPs until explicitly enabled.
        assert!(!is_allowed_origin(Some("http://192.168.1.42:8765")));

        // LAN policy accepts RFC1918 / Tailscale / single-label `.local` hosts & extra allowlist.
        let lan_policy = OriginPolicy {
            allow_lan: true,
            extra_origins: vec!["https://star.my-guild.org:8443".to_string()],
        };
        assert!(is_allowed_origin_with_policy(
            Some("http://192.168.1.42:8765"),
            &lan_policy
        ));
        assert!(is_allowed_origin_with_policy(
            Some("http://10.0.0.8:8765"),
            &lan_policy
        ));
        assert!(is_allowed_origin_with_policy(
            Some("http://172.20.10.2:8765"),
            &lan_policy
        ));
        assert!(is_allowed_origin_with_policy(
            Some("http://100.88.12.3:8765"),
            &lan_policy
        ));
        assert!(is_allowed_origin_with_policy(
            Some("http://leehow-mac.local:8765"),
            &lan_policy
        ));
        assert!(is_allowed_origin_with_policy(
            Some("https://star.my-guild.org:8443"),
            &lan_policy
        ));
        // Still rejects public/lookalike domains even with LAN enabled!
        assert!(!is_allowed_origin_with_policy(
            Some("https://evil.com"),
            &lan_policy
        ));
        assert!(!is_allowed_origin_with_policy(
            Some("http://192.168.1.42.evil.com:8765"),
            &lan_policy
        ));
        assert!(!is_allowed_origin_with_policy(
            Some("http://evil.local.attacker.com:8765"),
            &lan_policy
        ));
    }

    #[test]
    fn client_ws_msg_deserializes_all_variants() {
        let hello: ClientWsMsg =
            serde_json::from_str(r#"{"type":"hello","token":"lord_abc","last_rev":3}"#).unwrap();
        assert!(matches!(
            hello,
            ClientWsMsg::Hello {
                ref token,
                last_rev: Some(3),
                observer: false,
            } if token == "lord_abc"
        ));

        let vote: ClientWsMsg =
            serde_json::from_str(r#"{"type":"clock_vote","paused":false,"speed":3}"#).unwrap();
        assert!(matches!(
            vote,
            ClientWsMsg::ClockVote {
                paused: false,
                speed: 3
            }
        ));

        let step: ClientWsMsg =
            serde_json::from_str(r#"{"type":"step_days","days":30}"#).unwrap();
        assert!(matches!(step, ClientWsMsg::StepDays { days: 30 }));

        let toggle: ClientWsMsg =
            serde_json::from_str(r#"{"type":"toggle_ai","enabled":true}"#).unwrap();
        assert!(matches!(toggle, ClientWsMsg::ToggleAi { enabled: true }));

        let req_snap: ClientWsMsg =
            serde_json::from_str(r#"{"type":"request_snapshot"}"#).unwrap();
        assert!(matches!(req_snap, ClientWsMsg::RequestSnapshot));

        let reload: ClientWsMsg = serde_json::from_str(r#"{"type":"reload_lua"}"#).unwrap();
        assert!(matches!(reload, ClientWsMsg::ReloadLua));

        let cmd: ClientWsMsg = serde_json::from_str(
            r#"{"type":"cmd","nonce":7,"target_day":1,"cmd":{"type":"set_poll_tax_tier","tier":"high"}}"#,
        )
        .unwrap();
        assert!(matches!(
            cmd,
            ClientWsMsg::Cmd {
                nonce: 7,
                target_day: Some(1),
                ..
            }
        ));
    }
}
