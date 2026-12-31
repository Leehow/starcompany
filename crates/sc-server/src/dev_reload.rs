//! Development UI Hot-Reload Infrastructure for StarCompany (`sc-server`).
//!
//! Features (zero external bundler, zero extra crates):
//! - Lightweight debounced filesystem polling over `web/` (~220 files, <1ms per scan).
//! - Server-Sent Events stream (`GET /api/dev/ui-events`) + status (`GET /api/dev/ui-status`)
//!   + loopback manual trigger (`POST /api/dev/ui-reload`).
//! - Static file serving with `Cache-Control: no-store` when hot-reload is enabled.
//! - Transparent `?hmr=<gen>` cache-busting rewrites for:
//!   - CSS `@import` and relative `url(...)` assets (defeating browser/WebKit memory caches),
//!   - JS ES module transitive relative `import` / `export ... from` / `import('...')` specifiers
//!     so the browser loads a 100% fresh UI module graph without disconnecting WebSocket.

use std::collections::{BTreeMap, BTreeSet};
use std::convert::Infallible;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::body::Body;
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode, Uri};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use futures_util::stream::{self, Stream};
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiReloadKind {
    Css,
    Asset,
    Js,
    Kernel,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiReloadEvent {
    pub gen: u64,
    pub boot_id: String,
    pub kind: UiReloadKind,
    pub has_css: bool,
    pub has_js: bool,
    pub has_asset: bool,
    pub files: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiHotReloadStatus {
    pub enabled: bool,
    pub boot_id: String,
    pub gen: u64,
    pub clients: usize,
    pub last_event: Option<UiReloadEvent>,
}

pub struct UiHotReloadHub {
    enabled: bool,
    web_dir: PathBuf,
    canonical_web_dir: Option<PathBuf>,
    boot_id: String,
    gen: AtomicU64,
    clients: AtomicUsize,
    tx: broadcast::Sender<UiReloadEvent>,
    last_event: RwLock<Option<UiReloadEvent>>,
}

struct ClientGuard(Arc<UiHotReloadHub>);

impl Drop for ClientGuard {
    fn drop(&mut self) {
        self.0.clients.fetch_sub(1, Ordering::Relaxed);
    }
}

impl UiHotReloadHub {
    pub fn new(web_dir: PathBuf, enabled: bool) -> Arc<Self> {
        let now_nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let short_id = ((now_nanos as u64) & 0xFFFF_FFFF_FFFF) ^ ((std::process::id() as u64) << 16);
        let boot_id = format!("{short_id:x}");
        let canonical_web_dir = std::fs::canonicalize(&web_dir).ok();
        let (tx, _rx) = broadcast::channel(64);
        let hub = Arc::new(Self {
            enabled,
            web_dir,
            canonical_web_dir,
            boot_id,
            gen: AtomicU64::new(0),
            clients: AtomicUsize::new(0),
            tx,
            last_event: RwLock::new(None),
        });
        if enabled {
            Self::spawn_watcher(Arc::clone(&hub));
        }
        hub
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    pub fn current_gen(&self) -> u64 {
        self.gen.load(Ordering::Relaxed)
    }

    pub fn status(&self) -> UiHotReloadStatus {
        let last_event = self.last_event.read().ok().and_then(|g| g.clone());
        UiHotReloadStatus {
            enabled: self.enabled,
            boot_id: self.boot_id.clone(),
            gen: self.current_gen(),
            clients: self.clients.load(Ordering::Relaxed),
            last_event,
        }
    }

    pub fn emit_files(&self, files: Vec<String>) -> Option<UiReloadEvent> {
        let event = classify_changes(&self.boot_id, &self.gen, files)?;
        if let Ok(mut guard) = self.last_event.write() {
            *guard = Some(event.clone());
        }
        let _ = self.tx.send(event.clone());
        Some(event)
    }

    pub fn emit_manual(&self, kind: UiReloadKind, files: Vec<String>) -> UiReloadEvent {
        let gen = self.gen.fetch_add(1, Ordering::SeqCst) + 1;
        let has_css = matches!(kind, UiReloadKind::Css)
            || files.iter().any(|f| f.ends_with(".css"));
        let has_js = matches!(kind, UiReloadKind::Js)
            || files.iter().any(|f| f.ends_with(".js") || f.ends_with(".mjs"));
        let has_asset = matches!(kind, UiReloadKind::Asset)
            || files.iter().any(|f| f.starts_with("assets/"));
        let event = UiReloadEvent {
            gen,
            boot_id: self.boot_id.clone(),
            kind,
            has_css,
            has_js,
            has_asset,
            files,
        };
        if let Ok(mut guard) = self.last_event.write() {
            *guard = Some(event.clone());
        }
        let _ = self.tx.send(event.clone());
        event
    }

    fn spawn_watcher(hub: Arc<Self>) {
        tokio::spawn(async move {
            let poll_interval = Duration::from_millis(200);
            let max_debounce = Duration::from_millis(700);
            let mut baseline = scan_web_dir(&hub.web_dir);
            let mut pending: BTreeSet<String> = BTreeSet::new();
            let mut first_dirty: Option<Instant> = None;

            loop {
                tokio::time::sleep(poll_interval).await;
                let current = scan_web_dir(&hub.web_dir);
                let delta = diff_snapshots(&baseline, &current);
                if !delta.is_empty() {
                    baseline = current;
                    if first_dirty.is_none() {
                        first_dirty = Some(Instant::now());
                    }
                    for path in delta {
                        pending.insert(path);
                    }
                    if first_dirty
                        .map(|t| t.elapsed() >= max_debounce)
                        .unwrap_or(false)
                    {
                        let batch: Vec<String> = pending.iter().cloned().collect();
                        pending.clear();
                        first_dirty = None;
                        hub.emit_files(batch);
                    }
                } else if !pending.is_empty() {
                    // Quiet tick reached: flush accumulated batch as one atomic UI reload event.
                    let batch: Vec<String> = pending.iter().cloned().collect();
                    pending.clear();
                    first_dirty = None;
                    hub.emit_files(batch);
                }
            }
        });
    }

    pub fn sse_response(self: Arc<Self>) -> Response {
        if !self.enabled {
            return (StatusCode::NOT_FOUND, "UI hot-reload is disabled").into_response();
        }
        self.clients.fetch_add(1, Ordering::Relaxed);
        let guard = ClientGuard(Arc::clone(&self));
        let rx = self.tx.subscribe();
        let hello_json = serde_json::json!({
            "enabled": true,
            "boot_id": self.boot_id,
            "gen": self.current_gen(),
        })
        .to_string();

        let stream = build_sse_stream(hello_json, rx, guard);
        let mut resp = Sse::new(stream)
            .keep_alive(
                KeepAlive::new()
                    .interval(Duration::from_secs(15))
                    .text("ping"),
            )
            .into_response();
        resp.headers_mut().insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-cache, no-store"),
        );
        resp.headers_mut()
            .insert("x-accel-buffering", HeaderValue::from_static("no"));
        resp
    }

    /// Serve files from `web/` with `Cache-Control: no-store` and optional `?hmr=<gen>`
    /// transitive specifier/import cache-busting for CSS and JS files.
    pub async fn serve_web_request(&self, method: &Method, uri: &Uri) -> Response {
        if method != Method::GET && method != Method::HEAD {
            return StatusCode::METHOD_NOT_ALLOWED.into_response();
        }

        let rel_path = match sanitize_web_rel_path(uri.path()) {
            Some(p) => p,
            None => return StatusCode::BAD_REQUEST.into_response(),
        };

        let mut target = self.web_dir.join(&rel_path);
        if target.is_dir() {
            target = target.join("index.html");
        }

        let canonical_file = match std::fs::canonicalize(&target) {
            Ok(p) => p,
            Err(_) => return StatusCode::NOT_FOUND.into_response(),
        };
        if let Some(ref root) = self.canonical_web_dir {
            if !canonical_file.starts_with(root) {
                return StatusCode::FORBIDDEN.into_response();
            }
        }
        if !canonical_file.is_file() {
            return StatusCode::NOT_FOUND.into_response();
        }

        let bytes = match tokio::fs::read(&canonical_file).await {
            Ok(b) => b,
            Err(_) => return StatusCode::NOT_FOUND.into_response(),
        };

        let ext = canonical_file
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        let content_type = mime_for_ext(&ext);

        let hmr_token = extract_hmr_query_token(uri.query());
        let boot_hmr = format!("{}-{}", self.boot_id, self.current_gen());
        let final_bytes = match (hmr_token.as_deref(), ext.as_str()) {
            (_, "html" | "htm") if self.enabled => match std::str::from_utf8(&bytes) {
                Ok(text) => rewrite_html_entry(text, &boot_hmr).into_bytes(),
                Err(_) => bytes,
            },
            (Some(hmr), "js" | "mjs") => match std::str::from_utf8(&bytes) {
                Ok(text) => rewrite_esm_specifiers(text, hmr).into_bytes(),
                Err(_) => bytes,
            },
            (Some(hmr), "css") => match std::str::from_utf8(&bytes) {
                Ok(text) => rewrite_css_urls(text, hmr).into_bytes(),
                Err(_) => bytes,
            },
            _ => bytes,
        };

        let mut headers = HeaderMap::new();
        headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
        headers.insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-store, no-cache, must-revalidate"),
        );
        headers.insert(header::PRAGMA, HeaderValue::from_static("no-cache"));
        if let Ok(len_val) = HeaderValue::from_str(&final_bytes.len().to_string()) {
            headers.insert(header::CONTENT_LENGTH, len_val);
        }

        let body = if method == Method::HEAD {
            Body::empty()
        } else {
            Body::from(final_bytes)
        };
        (StatusCode::OK, headers, body).into_response()
    }
}

fn build_sse_stream(
    hello_json: String,
    rx: broadcast::Receiver<UiReloadEvent>,
    guard: ClientGuard,
) -> impl Stream<Item = Result<Event, Infallible>> {
    let initial = stream::once(async move {
        Ok::<Event, Infallible>(Event::default().event("hello").data(hello_json))
    });
    let updates = stream::unfold((rx, guard), |(mut rx, guard)| async move {
        loop {
            match rx.recv().await {
                Ok(ev) => {
                    let payload = serde_json::to_string(&ev).unwrap_or_else(|_| "{}".into());
                    let sse_ev = Event::default()
                        .id(ev.gen.to_string())
                        .event("reload")
                        .data(payload);
                    return Some((Ok(sse_ev), (rx, guard)));
                }
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => return None,
            }
        }
    });
    futures_util::StreamExt::chain(initial, updates)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FileStamp {
    len: u64,
    mtime_nanos: u128,
}

fn is_ignored_name(name: &str) -> bool {
    name.starts_with('.')
        || name.ends_with('~')
        || name.ends_with(".swp")
        || name.ends_with(".swo")
        || name.ends_with(".tmp")
        || name.ends_with(".bak")
        || name.starts_with('#')
        || name == "node_modules"
}

fn scan_web_dir(root: &Path) -> BTreeMap<String, FileStamp> {
    let mut out = BTreeMap::new();
    let mut stack = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, prefix)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let file_name = entry.file_name();
            let Some(name) = file_name.to_str() else {
                continue;
            };
            if is_ignored_name(name) {
                continue;
            }
            let path = entry.path();
            let rel = if prefix.is_empty() {
                name.to_string()
            } else {
                format!("{prefix}/{name}")
            };
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_dir() {
                stack.push((path, rel));
            } else if meta.is_file() {
                let mtime_nanos = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_nanos())
                    .unwrap_or(0);
                out.insert(
                    rel,
                    FileStamp {
                        len: meta.len(),
                        mtime_nanos,
                    },
                );
            }
        }
    }
    out
}

fn diff_snapshots(
    prev: &BTreeMap<String, FileStamp>,
    curr: &BTreeMap<String, FileStamp>,
) -> Vec<String> {
    let mut changed = Vec::new();
    for (k, v) in curr {
        if prev.get(k) != Some(v) {
            changed.push(k.clone());
        }
    }
    for k in prev.keys() {
        if !curr.contains_key(k) {
            changed.push(k.clone());
        }
    }
    changed
}

fn is_kernel_file(rel: &str) -> bool {
    matches!(
        rel,
        "index.html"
            | "js/v2_client.js"
            | "js/v2/runtime/store.js"
            | "js/v2/runtime/commands.js"
            | "js/v2/runtime/hot_reload.js"
    )
}

fn classify_changes(
    boot_id: &str,
    gen_counter: &AtomicU64,
    files: Vec<String>,
) -> Option<UiReloadEvent> {
    let mut has_kernel = false;
    let mut has_js = false;
    let mut has_css = false;
    let mut has_asset = false;
    let mut relevant = Vec::new();

    for f in files {
        // Ignore legacy V1 standalone HTML so editing legacy docs does not disrupt V2 sessions.
        if f == "legacy.html" {
            continue;
        }
        if is_kernel_file(&f) {
            has_kernel = true;
            relevant.push(f);
        } else if f.ends_with(".js") || f.ends_with(".mjs") {
            has_js = true;
            relevant.push(f);
        } else if f.ends_with(".css") {
            has_css = true;
            relevant.push(f);
        } else if f.starts_with("assets/") {
            has_asset = true;
            relevant.push(f);
        }
    }

    if relevant.is_empty() {
        return None;
    }

    let kind = if has_kernel {
        UiReloadKind::Kernel
    } else if has_js {
        UiReloadKind::Js
    } else if has_css {
        UiReloadKind::Css
    } else {
        UiReloadKind::Asset
    };

    let gen = gen_counter.fetch_add(1, Ordering::SeqCst) + 1;
    Some(UiReloadEvent {
        gen,
        boot_id: boot_id.to_string(),
        kind,
        has_css,
        has_js,
        has_asset,
        files: relevant,
    })
}

fn sanitize_web_rel_path(uri_path: &str) -> Option<PathBuf> {
    let trimmed = uri_path.trim_start_matches('/');
    if trimmed.is_empty() {
        return Some(PathBuf::from("index.html"));
    }
    let mut out = PathBuf::new();
    for raw_seg in trimmed.split('/') {
        if raw_seg.is_empty() {
            continue;
        }
        let decoded = percent_decode_segment(raw_seg)?;
        if decoded.contains('\0') || decoded.contains('\\') || decoded.contains('/') {
            return None;
        }
        let p = Path::new(&decoded);
        let mut comps = p.components();
        match (comps.next(), comps.next()) {
            (Some(Component::Normal(c)), None) => out.push(c),
            _ => return None,
        }
    }
    if out.as_os_str().is_empty() {
        Some(PathBuf::from("index.html"))
    } else {
        Some(out)
    }
}

fn percent_decode_segment(seg: &str) -> Option<String> {
    let bytes = seg.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let hi = (bytes[i + 1] as char).to_digit(16)?;
            let lo = (bytes[i + 2] as char).to_digit(16)?;
            out.push(((hi << 4) | lo) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn extract_hmr_query_token(query: Option<&str>) -> Option<String> {
    let q = query?;
    for pair in q.split('&') {
        if let Some(val) = pair.strip_prefix("hmr=") {
            if !val.is_empty()
                && val.len() <= 32
                && val
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            {
                return Some(val.to_string());
            }
        }
    }
    None
}

fn mime_for_ext(ext: &str) -> &'static str {
    match ext {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "application/javascript; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "wasm" => "application/wasm",
        "txt" | "md" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

fn append_hmr_param(spec: &str, hmr: &str, require_js_ext: bool) -> Option<String> {
    let trimmed = spec.trim();
    if trimmed.is_empty()
        || trimmed.starts_with("http://")
        || trimmed.starts_with("https://")
        || trimmed.starts_with("//")
        || trimmed.starts_with("data:")
        || trimmed.starts_with("blob:")
        || trimmed.starts_with('#')
    {
        return None;
    }
    if require_js_ext
        && !(trimmed.starts_with("./") || trimmed.starts_with("../") || trimmed.starts_with('/'))
    {
        return None;
    }

    let (before_hash, hash) = match trimmed.find('#') {
        Some(idx) => (&trimmed[..idx], &trimmed[idx..]),
        None => (trimmed, ""),
    };
    let (path_part, query_part) = match before_hash.find('?') {
        Some(idx) => (&before_hash[..idx], Some(&before_hash[idx + 1..])),
        None => (before_hash, None),
    };

    if require_js_ext {
        if !(path_part.ends_with(".js") || path_part.ends_with(".mjs")) {
            return None;
        }
    }

    let next_query = match query_part {
        Some(q) if !q.is_empty() => {
            let mut parts: Vec<String> = q
                .split('&')
                .filter(|p| !p.starts_with("hmr="))
                .map(|p| p.to_string())
                .collect();
            parts.push(format!("hmr={hmr}"));
            parts.join("&")
        }
        _ => format!("hmr={hmr}"),
    };
    Some(format!("{path_part}?{next_query}{hash}"))
}

/// Inject `?hmr=<boot_hmr>` into local CSS `<link>` hrefs and inline `<script type="module">`
/// ESM imports inside served HTML entry pages so cold loads bypass any pre-existing browser disk cache.
pub fn rewrite_html_entry(src: &str, hmr: &str) -> String {
    let mut out = String::with_capacity(src.len() + 128);
    let mut i = 0;
    let bytes = src.as_bytes();
    let len = bytes.len();

    while i < len {
        // Rewrite inline `<script type="module">...</script>` imports.
        if src[i..].starts_with("<script") {
            if let Some(gt_rel) = src[i..].find('>') {
                let tag = &src[i..=i + gt_rel];
                out.push_str(tag);
                i += gt_rel + 1;
                let lower_tag = tag.to_ascii_lowercase();
                if lower_tag.contains("type=\"module\"") || lower_tag.contains("type='module'") {
                    if let Some(end_rel) = src[i..].to_ascii_lowercase().find("</script>") {
                        let script_body = &src[i..i + end_rel];
                        out.push_str(&rewrite_esm_specifiers(script_body, hmr));
                        out.push_str(&src[i + end_rel..i + end_rel + 9]);
                        i += end_rel + 9;
                        continue;
                    }
                }
                continue;
            }
        }

        // Rewrite local stylesheet `href="css/..."` (or `href="./css/..."` / `href="/css/..."`).
        if src[i..].starts_with("href=\"") || src[i..].starts_with("href='") {
            let quote = bytes[i + 5];
            out.push_str(&src[i..i + 6]);
            i += 6;
            let val_start = i;
            while i < len && bytes[i] != quote {
                i += 1;
            }
            let raw = &src[val_start..i];
            if raw.ends_with(".css") || raw.contains(".css?") {
                if let Some(rewritten) = append_hmr_param(raw, hmr, false) {
                    out.push_str(&rewritten);
                } else {
                    out.push_str(raw);
                }
            } else {
                out.push_str(raw);
            }
            if i < len {
                out.push(quote as char);
                i += 1;
            }
            continue;
        }

        let ch = src[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Rewrite CSS `@import` and relative `url(...)` references to carry `?hmr=<gen>`,
/// skipping CSS comments (`/* ... */`).
pub fn rewrite_css_urls(src: &str, hmr: &str) -> String {
    let bytes = src.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len + 256);
    let mut i = 0;

    while i < len {
        // CSS block comment
        if bytes[i] == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            let start = i;
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(len);
            out.push_str(&src[start..i]);
            continue;
        }

        // `url(...)`
        if i + 4 <= len
            && src[i..].len() >= 4
            && bytes[i].eq_ignore_ascii_case(&b'u')
            && bytes[i + 1].eq_ignore_ascii_case(&b'r')
            && bytes[i + 2].eq_ignore_ascii_case(&b'l')
            && bytes[i + 3] == b'('
            && (i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'-' || bytes[i - 1] == b'_'))
        {
            out.push_str(&src[i..i + 4]);
            i += 4;
            let ws_start = i;
            while i < len && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            out.push_str(&src[ws_start..i]);
            if i < len && (bytes[i] == b'"' || bytes[i] == b'\'') {
                let quote = bytes[i];
                out.push(quote as char);
                i += 1;
                let str_start = i;
                while i < len && bytes[i] != quote {
                    if bytes[i] == b'\\' && i + 1 < len {
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                let raw = &src[str_start..i];
                if let Some(rewritten) = append_hmr_param(raw, hmr, false) {
                    out.push_str(&rewritten);
                } else {
                    out.push_str(raw);
                }
                if i < len {
                    out.push(quote as char);
                    i += 1;
                }
            } else {
                let url_start = i;
                while i < len && bytes[i] != b')' && !bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                let raw = &src[url_start..i];
                if let Some(rewritten) = append_hmr_param(raw, hmr, false) {
                    out.push_str(&rewritten);
                } else {
                    out.push_str(raw);
                }
            }
            continue;
        }

        // `@import "..."` / `@import '...'` (non-url form)
        if bytes[i] == b'@'
            && i + 7 <= len
            && src[i + 1..i + 7].eq_ignore_ascii_case("import")
            && (i + 7 == len || bytes[i + 7].is_ascii_whitespace())
        {
            out.push_str(&src[i..i + 7]);
            i += 7;
            let ws_start = i;
            while i < len && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            out.push_str(&src[ws_start..i]);
            if i < len && (bytes[i] == b'"' || bytes[i] == b'\'') {
                let quote = bytes[i];
                out.push(quote as char);
                i += 1;
                let str_start = i;
                while i < len && bytes[i] != quote {
                    if bytes[i] == b'\\' && i + 1 < len {
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                let raw = &src[str_start..i];
                if let Some(rewritten) = append_hmr_param(raw, hmr, false) {
                    out.push_str(&rewritten);
                } else {
                    out.push_str(raw);
                }
                if i < len {
                    out.push(quote as char);
                    i += 1;
                }
            }
            continue;
        }

        let ch = src[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PrevToken {
    ExprStart,
    ValueEnd,
    Dot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ModuleClause {
    None,
    /// Immediately after top-level `import` — could be `import '...'`, `import ... from '...'`, or `import('...')`.
    ImportStart,
    /// Immediately after `import` inside braces — only `import('...')` is valid here.
    DynamicImportMaybe,
    /// Inside `import ...` or `export ...` waiting for `from` keyword.
    WaitingFrom,
    /// Immediately after `from` inside an `import`/`export` clause — next string is the module specifier.
    ExpectSpecifier,
    /// Inside `import(` — next string (if followed by `)` or `,`) is a dynamic import specifier.
    DynamicImportOpen,
}

fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_' || b == b'$' || b >= 0x80
}

fn is_ident_continue(b: u8) -> bool {
    is_ident_start(b) || b.is_ascii_digit()
}

fn is_regex_prefix_keyword(ident: &str) -> bool {
    matches!(
        ident,
        "return"
            | "throw"
            | "case"
            | "in"
            | "of"
            | "instanceof"
            | "typeof"
            | "void"
            | "delete"
            | "yield"
            | "await"
            | "new"
            | "else"
            | "do"
    )
}

/// Rewrite ES module relative `.js` / `.mjs` specifiers inside `import`, `export ... from`,
/// and static-literal `import('...')` expressions so transitive module graphs reload atomically.
///
/// Properly skips line/block comments, string literals, template literals (including nested `${...}`),
/// and JS regex literals so embedded HTML or comments are never corrupted.
pub fn rewrite_esm_specifiers(src: &str, hmr: &str) -> String {
    let bytes = src.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len + 256);
    let mut i = 0;

    let mut brace_depth: usize = 0;
    let mut tpl_brace_stack: Vec<usize> = Vec::new();
    let mut prev = PrevToken::ExprStart;
    let mut clause = ModuleClause::None;

    while i < len {
        let b = bytes[i];

        // Whitespace
        if b.is_ascii_whitespace() {
            let start = i;
            while i < len && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            out.push_str(&src[start..i]);
            continue;
        }

        // Line comment `// ...`
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            let start = i;
            i += 2;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            out.push_str(&src[start..i]);
            continue;
        }

        // Block comment `/* ... */`
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            let start = i;
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(len);
            out.push_str(&src[start..i]);
            continue;
        }

        // Regex literal vs division operator
        if b == b'/' && prev == PrevToken::ExprStart {
            let start = i;
            i += 1;
            let mut in_class = false;
            while i < len {
                let c = bytes[i];
                if c == b'\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if c == b'[' {
                    in_class = true;
                } else if c == b']' {
                    in_class = false;
                } else if c == b'/' && !in_class {
                    i += 1;
                    while i < len && bytes[i].is_ascii_alphabetic() {
                        i += 1;
                    }
                    break;
                } else if c == b'\n' {
                    break;
                }
                i += 1;
            }
            out.push_str(&src[start..i]);
            prev = PrevToken::ValueEnd;
            clause = ModuleClause::None;
            continue;
        }

        // String literal `'...'` or `"..."`
        if b == b'\'' || b == b'"' {
            let quote = b;
            let str_open = i;
            i += 1;
            let content_start = i;
            while i < len && bytes[i] != quote {
                if bytes[i] == b'\\' && i + 1 < len {
                    i += 2;
                } else {
                    i += 1;
                }
            }
            let content_end = i;
            if i < len {
                i += 1;
            }
            let should_rewrite = match clause {
                ModuleClause::ImportStart | ModuleClause::ExpectSpecifier => true,
                ModuleClause::DynamicImportOpen => {
                    let mut j = i;
                    while j < len && bytes[j].is_ascii_whitespace() {
                        j += 1;
                    }
                    j < len && (bytes[j] == b')' || bytes[j] == b',')
                }
                _ => false,
            };
            if should_rewrite {
                let raw = &src[content_start..content_end];
                if let Some(rewritten) = append_hmr_param(raw, hmr, true) {
                    out.push(quote as char);
                    out.push_str(&rewritten);
                    out.push(quote as char);
                } else {
                    out.push_str(&src[str_open..i]);
                }
            } else {
                out.push_str(&src[str_open..i]);
            }
            clause = ModuleClause::None;
            prev = PrevToken::ValueEnd;
            continue;
        }

        // Template literal `` `...` ``
        if b == b'`' {
            let start = i;
            i += 1;
            let mut closed = false;
            while i < len {
                let c = bytes[i];
                if c == b'\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if c == b'$' && i + 1 < len && bytes[i + 1] == b'{' {
                    i += 2;
                    tpl_brace_stack.push(brace_depth);
                    brace_depth += 1;
                    out.push_str(&src[start..i]);
                    prev = PrevToken::ExprStart;
                    clause = ModuleClause::None;
                    closed = true;
                    break;
                }
                if c == b'`' {
                    i += 1;
                    out.push_str(&src[start..i]);
                    prev = PrevToken::ValueEnd;
                    clause = ModuleClause::None;
                    closed = true;
                    break;
                }
                i += 1;
            }
            if !closed {
                out.push_str(&src[start..len]);
            }
            continue;
        }

        // Closing `}` — might resume an enclosing template literal
        if b == b'}' {
            out.push('}');
            i += 1;
            brace_depth = brace_depth.saturating_sub(1);
            if tpl_brace_stack.last().copied() == Some(brace_depth) {
                tpl_brace_stack.pop();
                let start = i;
                let mut closed = false;
                while i < len {
                    let c = bytes[i];
                    if c == b'\\' && i + 1 < len {
                        i += 2;
                        continue;
                    }
                    if c == b'$' && i + 1 < len && bytes[i + 1] == b'{' {
                        i += 2;
                        tpl_brace_stack.push(brace_depth);
                        brace_depth += 1;
                        out.push_str(&src[start..i]);
                        prev = PrevToken::ExprStart;
                        clause = ModuleClause::None;
                        closed = true;
                        break;
                    }
                    if c == b'`' {
                        i += 1;
                        out.push_str(&src[start..i]);
                        prev = PrevToken::ValueEnd;
                        clause = ModuleClause::None;
                        closed = true;
                        break;
                    }
                    i += 1;
                }
                if !closed {
                    out.push_str(&src[start..len]);
                }
            } else {
                prev = PrevToken::ExprStart;
            }
            continue;
        }

        if b == b'{' {
            out.push('{');
            i += 1;
            brace_depth += 1;
            if clause == ModuleClause::ImportStart {
                clause = ModuleClause::WaitingFrom;
            }
            prev = PrevToken::ExprStart;
            continue;
        }

        // Identifier / keyword
        if is_ident_start(b) {
            let start = i;
            let ch = src[i..].chars().next().unwrap();
            i += ch.len_utf8();
            while i < len && is_ident_continue(bytes[i]) {
                let c = src[i..].chars().next().unwrap();
                i += c.len_utf8();
            }
            let ident = &src[start..i];
            out.push_str(ident);

            if prev != PrevToken::Dot {
                if ident == "import" {
                    clause = if brace_depth == 0 {
                        ModuleClause::ImportStart
                    } else {
                        ModuleClause::DynamicImportMaybe
                    };
                } else if ident == "export" && brace_depth == 0 {
                    clause = ModuleClause::WaitingFrom;
                } else if ident == "from"
                    && matches!(clause, ModuleClause::ImportStart | ModuleClause::WaitingFrom)
                    && brace_depth == 0
                {
                    clause = ModuleClause::ExpectSpecifier;
                } else if clause == ModuleClause::ImportStart {
                    clause = if brace_depth == 0 {
                        ModuleClause::WaitingFrom
                    } else {
                        ModuleClause::None
                    };
                } else if clause == ModuleClause::WaitingFrom
                    && brace_depth == 0
                    && matches!(
                        ident,
                        "function" | "class" | "const" | "let" | "var" | "async" | "default"
                    )
                {
                    // `export function/const/default ...` has no `from`.
                    clause = ModuleClause::None;
                } else if matches!(
                    clause,
                    ModuleClause::DynamicImportMaybe | ModuleClause::DynamicImportOpen
                ) {
                    clause = ModuleClause::None;
                }
            } else if matches!(
                clause,
                ModuleClause::ImportStart | ModuleClause::DynamicImportMaybe
            ) {
                // `import.meta`
                clause = ModuleClause::None;
            }

            prev = if is_regex_prefix_keyword(ident) {
                PrevToken::ExprStart
            } else {
                PrevToken::ValueEnd
            };
            continue;
        }

        // Numeric literal
        if b.is_ascii_digit() {
            let start = i;
            while i < len
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'.' || bytes[i] == b'_')
            {
                i += 1;
            }
            out.push_str(&src[start..i]);
            prev = PrevToken::ValueEnd;
            if clause != ModuleClause::WaitingFrom {
                clause = ModuleClause::None;
            }
            continue;
        }

        // Punctuation
        out.push(b as char);
        i += 1;
        match b {
            b'(' => {
                if matches!(
                    clause,
                    ModuleClause::ImportStart | ModuleClause::DynamicImportMaybe
                ) {
                    clause = ModuleClause::DynamicImportOpen;
                } else {
                    clause = ModuleClause::None;
                }
                prev = PrevToken::ExprStart;
            }
            b';' => {
                clause = ModuleClause::None;
                prev = PrevToken::ExprStart;
            }
            b'.' => {
                if clause == ModuleClause::ImportStart {
                    // `import.meta`
                    clause = ModuleClause::None;
                }
                prev = PrevToken::Dot;
            }
            b')' | b']' => {
                clause = ModuleClause::None;
                prev = PrevToken::ValueEnd;
            }
            b'*' | b',' => {
                if clause == ModuleClause::ImportStart {
                    clause = if brace_depth == 0 {
                        ModuleClause::WaitingFrom
                    } else {
                        ModuleClause::None
                    };
                }
                prev = PrevToken::ExprStart;
            }
            b'=' => {
                // `export default ...` or assignment terminates any export-from expectation
                if clause == ModuleClause::WaitingFrom && brace_depth == 0 {
                    clause = ModuleClause::None;
                }
                prev = PrevToken::ExprStart;
            }
            _ => {
                if clause != ModuleClause::WaitingFrom {
                    clause = ModuleClause::None;
                }
                prev = PrevToken::ExprStart;
            }
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrites_html_entry_css_and_module_script_for_cold_cache_busting() {
        let html = r#"<!doctype html>
<head>
  <link rel="icon" href="data:image/svg+xml,foo">
  <link rel="stylesheet" href="css/entry_v2.css">
</head>
<body>
  <script type="module">
    import {initV2App} from './js/v2_client.js'
    initV2App(document.getElementById('v2AppMount'))
  </script>
</body>"#;
        let out = rewrite_html_entry(html, "abc-3");
        assert!(out.contains(r#"href="data:image/svg+xml,foo""#));
        assert!(out.contains(r#"href="css/entry_v2.css?hmr=abc-3""#));
        assert!(out.contains("import {initV2App} from './js/v2_client.js?hmr=abc-3'"));
    }

    #[test]
    fn rewrites_css_imports_and_urls_without_touching_comments_or_data_uris() {
        let css = r#"
/* @import url("./ignored.css"); */
@layer legacy, tokens;
@import url("./imperial.css") layer(legacy);
@import "./v2/tokens.css" layer(tokens);
.hero {
  background: url("../assets/v2/lobby_hero.jpg"), url('data:image/svg+xml,<svg/>'), url(https://cdn.example/a.png);
}
"#;
        let out = rewrite_css_urls(css, "7");
        assert!(out.contains("/* @import url(\"./ignored.css\"); */"));
        assert!(out.contains("@import url(\"./imperial.css?hmr=7\") layer(legacy);"));
        assert!(out.contains("@import \"./v2/tokens.css?hmr=7\" layer(tokens);"));
        assert!(out.contains("url(\"../assets/v2/lobby_hero.jpg?hmr=7\")"));
        assert!(out.contains("url('data:image/svg+xml,<svg/>')"));
        assert!(out.contains("url(https://cdn.example/a.png)"));
    }

    #[test]
    fn rewrites_esm_imports_exports_and_dynamic_imports_safely() {
        let js = r#"
// import fake from './commented.js';
/* export * from './block.js'; */
import { a, b } from './hud.js';
import {
  x,
  y,
} from '../ui/primitives.js';
import './side_effect.js';
export { foo } from './bar.js';
export * from './baz.mjs';
const tpl = `import { no } from './inside_template.js' ${1 + 2} from './still_tpl.js'`;
const re = /import foo from '\.\/regex\.js'/g;
const kernel = import.meta.url;
async function load() {
  return import('./lazy.js');
}
"#;
        let out = rewrite_esm_specifiers(js, "42");
        assert!(out.contains("// import fake from './commented.js';"));
        assert!(out.contains("/* export * from './block.js'; */"));
        assert!(out.contains("import { a, b } from './hud.js?hmr=42';"));
        assert!(out.contains("from '../ui/primitives.js?hmr=42';"));
        assert!(out.contains("import './side_effect.js?hmr=42';"));
        assert!(out.contains("export { foo } from './bar.js?hmr=42';"));
        assert!(out.contains("export * from './baz.mjs?hmr=42';"));
        assert!(out.contains("`import { no } from './inside_template.js' ${1 + 2} from './still_tpl.js'`"));
        assert!(out.contains(r#"/import foo from '\.\/regex\.js'/g"#));
        assert!(out.contains("import.meta.url"));
        assert!(out.contains("import('./lazy.js?hmr=42')"));
    }

    #[test]
    fn rewrites_every_real_web_js_file_cleanly() {
        let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap();
        let web_js = repo_root.join("web").join("js");
        let mut count = 0usize;
        let mut stack = vec![web_js];
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(&dir).unwrap().flatten() {
                let p = entry.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.extension().and_then(|e| e.to_str()) == Some("js") {
                    let src = std::fs::read_to_string(&p).unwrap();
                    let rewritten = rewrite_esm_specifiers(&src, "99");
                    // Must preserve line count and never corrupt non-import text size wildly.
                    assert_eq!(
                        src.lines().count(),
                        rewritten.lines().count(),
                        "line count changed in {}",
                        p.display()
                    );
                    if src.contains("from './") || src.contains("from '../") {
                        assert!(
                            rewritten.contains("?hmr=99"),
                            "expected relative import rewrite in {}",
                            p.display()
                        );
                    }
                    count += 1;
                }
            }
        }
        assert!(count >= 40, "expected >= 40 JS files, checked {count}");
    }

    #[test]
    fn classifies_kernel_js_css_and_asset_changes() {
        let gen = AtomicU64::new(0);
        let css = classify_changes("b1", &gen, vec!["css/v2/tokens.css".into()]).unwrap();
        assert_eq!(css.kind, UiReloadKind::Css);
        assert!(css.has_css && !css.has_js);

        let js_and_css = classify_changes(
            "b1",
            &gen,
            vec!["css/v2/layout.css".into(), "js/v2/shell/hud.js".into()],
        )
        .unwrap();
        assert_eq!(js_and_css.kind, UiReloadKind::Js);
        assert!(js_and_css.has_css && js_and_css.has_js);

        let kernel = classify_changes(
            "b1",
            &gen,
            vec!["js/v2/shell/hud.js".into(), "js/v2_client.js".into()],
        )
        .unwrap();
        assert_eq!(kernel.kind, UiReloadKind::Kernel);

        let asset = classify_changes("b1", &gen, vec!["assets/v2/lobby_hero.jpg".into()]).unwrap();
        assert_eq!(asset.kind, UiReloadKind::Asset);

        assert!(classify_changes("b1", &gen, vec!["legacy.html".into()]).is_none());
    }

    #[test]
    fn rejects_path_traversal_segments() {
        assert!(sanitize_web_rel_path("/../Cargo.toml").is_none());
        assert!(sanitize_web_rel_path("/js/%2e%2e/secret").is_none());
        assert!(sanitize_web_rel_path("/js/foo%2fbar.js").is_none());
        assert_eq!(
            sanitize_web_rel_path("/").unwrap(),
            PathBuf::from("index.html")
        );
        assert_eq!(
            sanitize_web_rel_path("/js/v2/shell/hud.js").unwrap(),
            PathBuf::from("js/v2/shell/hud.js")
        );
    }

    #[tokio::test]
    async fn serves_no_store_and_rewrites_css_and_js_with_hmr_query() {
        let tmp = std::env::temp_dir().join(format!(
            "sc_dev_reload_serve_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(tmp.join("css")).unwrap();
        std::fs::create_dir_all(tmp.join("js")).unwrap();
        std::fs::write(
            tmp.join("css/entry.css"),
            "@import url(\"./tokens.css\") layer(tokens);\n",
        )
        .unwrap();
        std::fs::write(
            tmp.join("js/app.js"),
            "import { hud } from './hud.js';\nexport const x = hud;\n",
        )
        .unwrap();

        let hub = UiHotReloadHub::new(tmp.clone(), false);

        let css_uri: Uri = "/css/entry.css?hmr=11".parse().unwrap();
        let css_resp = hub.serve_web_request(&Method::GET, &css_uri).await;
        assert_eq!(css_resp.status(), StatusCode::OK);
        assert_eq!(
            css_resp.headers().get(header::CACHE_CONTROL).unwrap(),
            "no-store, no-cache, must-revalidate"
        );
        let css_body = axum::body::to_bytes(css_resp.into_body(), 1024 * 64)
            .await
            .unwrap();
        let css_text = String::from_utf8(css_body.to_vec()).unwrap();
        assert!(css_text.contains("./tokens.css?hmr=11"));

        let js_uri: Uri = "/js/app.js?hmr=11".parse().unwrap();
        let js_resp = hub.serve_web_request(&Method::GET, &js_uri).await;
        assert_eq!(js_resp.status(), StatusCode::OK);
        let js_body = axum::body::to_bytes(js_resp.into_body(), 1024 * 64)
            .await
            .unwrap();
        let js_text = String::from_utf8(js_body.to_vec()).unwrap();
        assert!(js_text.contains("from './hud.js?hmr=11'"));

        let bad_uri: Uri = "/../etc/passwd".parse().unwrap();
        let bad_resp = hub.serve_web_request(&Method::GET, &bad_uri).await;
        assert_eq!(bad_resp.status(), StatusCode::BAD_REQUEST);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn watcher_detects_and_debounces_css_and_js_edits() {
        let tmp = std::env::temp_dir().join(format!(
            "sc_dev_reload_watch_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(tmp.join("css")).unwrap();
        std::fs::create_dir_all(tmp.join("js")).unwrap();
        std::fs::write(tmp.join("css/tokens.css"), ":root { --a: 1; }\n").unwrap();
        std::fs::write(tmp.join("js/hud.js"), "export const v = 1;\n").unwrap();

        let hub = UiHotReloadHub::new(tmp.clone(), true);
        let mut rx = hub.tx.subscribe();

        // Allow watcher initial scan to settle.
        tokio::time::sleep(Duration::from_millis(260)).await;
        std::fs::write(tmp.join("css/tokens.css"), ":root { --a: 2; }\n").unwrap();

        let ev1 = tokio::time::timeout(Duration::from_secs(3), rx.recv())
            .await
            .expect("expected CSS reload event")
            .unwrap();
        assert_eq!(ev1.kind, UiReloadKind::Css);
        assert_eq!(ev1.files, vec!["css/tokens.css".to_string()]);

        // Simultaneous CSS + JS edits collapse into one consolidated Js event with has_css = true.
        std::fs::write(tmp.join("css/tokens.css"), ":root { --a: 3; }\n").unwrap();
        std::fs::write(tmp.join("js/hud.js"), "export const v = 2;\n").unwrap();

        let ev2 = tokio::time::timeout(Duration::from_secs(3), rx.recv())
            .await
            .expect("expected combined JS+CSS reload event")
            .unwrap();
        assert_eq!(ev2.kind, UiReloadKind::Js);
        assert!(ev2.has_css && ev2.has_js);
        assert!(ev2.files.contains(&"css/tokens.css".to_string()));
        assert!(ev2.files.contains(&"js/hud.js".to_string()));

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
