//! Web HTTP server hosting the native `web/` frontend and exposing `sc-app` RPC methods.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use clap::Parser;
use sc_app::{AppConfig, AppService};
use serde_json::{json, Value};
use tower_http::services::ServeDir;

#[derive(Debug, Parser)]
#[command(name = "sc-server", about = "StarCompany Web 控制台服务器")]
struct Cli {
    #[arg(long, default_value = "127.0.0.1")]
    host: String,
    #[arg(long, default_value_t = 8765)]
    port: u16,
    #[arg(long, default_value = ".")]
    root: PathBuf,
    #[arg(long)]
    db: Option<PathBuf>,
}

async fn health() -> impl IntoResponse {
    Json(json!({ "ok": true, "app": "StarCompany" }))
}

async fn rpc_dispatch(
    State(app): State<Arc<AppService>>,
    Path(method): Path<String>,
    body: Option<Json<Value>>,
) -> Response {
    let params = body.map(|Json(v)| v).unwrap_or_else(|| json!({}));
    match app.dispatch(&method, params) {
        Ok(result) => (StatusCode::OK, Json(result)).into_response(),
        Err(err) => {
            let status = StatusCode::from_u16(err.http_status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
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

pub fn router(app: Arc<AppService>, web_dir: PathBuf) -> Router {
    Router::new()
        .route("/api/health", get(health))
        .route("/api/{method}", post(rpc_dispatch))
        .with_state(app)
        .fallback_service(ServeDir::new(web_dir).append_index_html_on_directories(true))
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    let mut cfg = AppConfig::from_root(&cli.root);
    if let Some(db) = cli.db {
        cfg.db_path = db;
    }
    let web_dir = cli.root.join("web");
    let app = Arc::new(AppService::new(cfg).expect("初始化 StarCompany 应用服务失败"));

    let addr: SocketAddr = format!("{}:{}", cli.host, cli.port)
        .parse()
        .expect("无效的监听地址");
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("端口绑定失败");
    println!("StarCompany Web 控制台已启动: http://{addr}/");
    axum::serve(listener, router(app, web_dir))
        .await
        .expect("HTTP 服务异常退出");
}
