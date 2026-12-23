//! Minimal zero-extra-dependency async HTTP/1.1 JSON client over `tokio::net::TcpStream`.
//!
//! Works completely offline against localhost or LAN `sc-server` instances (IPv4, IPv6, DNS),
//! supports `Content-Length` and `Transfer-Encoding: chunked`, and surfaces crisp diagnostics.

use std::time::Duration;

use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

#[derive(Debug, Clone)]
pub struct ParsedBaseUrl {
    pub host: String,
    pub port: u16,
    pub host_header: String,
    pub base_path: String,
}

pub fn parse_http_base(raw: &str) -> Result<ParsedBaseUrl, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    let rest = trimmed
        .strip_prefix("http://")
        .ok_or_else(|| format!("目前 sc-cli 仅支持 http:// 服务地址（收到: {raw}）"))?;
    let (authority, base_path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], rest[idx..].to_string()),
        None => (rest, String::new()),
    };
    if authority.is_empty() {
        return Err(format!("无效的服务地址: {raw}"));
    }
    let (host, port) = if let Some(after_l) = authority.strip_prefix('[') {
        let end = after_l
            .find(']')
            .ok_or_else(|| format!("无效的 IPv6 地址: {raw}"))?;
        let h = &after_l[..end];
        let tail = &after_l[end + 1..];
        let p = if let Some(p_str) = tail.strip_prefix(':') {
            p_str
                .parse::<u16>()
                .map_err(|_| format!("无效端口号: {raw}"))?
        } else {
            80
        };
        (h.to_string(), p)
    } else if let Some((h, p_str)) = authority.rsplit_once(':') {
        let p = p_str
            .parse::<u16>()
            .map_err(|_| format!("无效端口号: {raw}"))?;
        (h.to_string(), p)
    } else {
        (authority.to_string(), 80)
    };
    let host_header = if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };
    Ok(ParsedBaseUrl {
        host,
        port,
        host_header,
        base_path,
    })
}

pub fn to_ws_url(http_base: &str, ws_path: &str) -> Result<String, String> {
    let parsed = parse_http_base(http_base)?;
    let path = if ws_path.starts_with('/') {
        format!("{}{}", parsed.base_path, ws_path)
    } else {
        format!("{}/{}", parsed.base_path, ws_path)
    };
    Ok(format!("ws://{}{}", parsed.host_header, path))
}

pub async fn get_json(base_url: &str, path: &str) -> Result<Value, String> {
    request_json(base_url, "GET", path, None).await
}

pub async fn post_json(base_url: &str, path: &str, body: &Value) -> Result<Value, String> {
    let payload = serde_json::to_vec(body).map_err(|e| format!("序列化请求 JSON 失败: {e}"))?;
    request_json(base_url, "POST", path, Some(&payload)).await
}

async fn request_json(
    base_url: &str,
    method: &str,
    path: &str,
    body: Option<&[u8]>,
) -> Result<Value, String> {
    let parsed = parse_http_base(base_url)?;
    let full_path = if path.starts_with('/') {
        format!("{}{}", parsed.base_path, path)
    } else {
        format!("{}/{}", parsed.base_path, path)
    };

    let connect_addr = if parsed.host.contains(':') {
        format!("[{}]:{}", parsed.host, parsed.port)
    } else {
        format!("{}:{}", parsed.host, parsed.port)
    };

    let mut stream = tokio::time::timeout(
        Duration::from_secs(10),
        TcpStream::connect(&connect_addr),
    )
    .await
    .map_err(|_| format!("连接服务端超时: {base_url}（请确认 sc-server 已启动）"))?
    .map_err(|e| format!("无法连接服务端 {base_url}: {e}（请先运行 cargo run --release -p sc-server）"))?;

    let mut req = format!(
        "{method} {full_path} HTTP/1.1\r\nHost: {}\r\nAccept: application/json\r\nConnection: close\r\n",
        parsed.host_header
    );
    if let Some(bytes) = body {
        req.push_str(&format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n\r\n",
            bytes.len()
        ));
        stream
            .write_all(req.as_bytes())
            .await
            .map_err(|e| format!("发送请求头失败: {e}"))?;
        stream
            .write_all(bytes)
            .await
            .map_err(|e| format!("发送请求体失败: {e}"))?;
    } else {
        req.push_str("\r\n");
        stream
            .write_all(req.as_bytes())
            .await
            .map_err(|e| format!("发送请求失败: {e}"))?;
    }
    stream
        .flush()
        .await
        .map_err(|e| format!("刷新请求缓冲失败: {e}"))?;

    let mut raw = Vec::new();
    tokio::time::timeout(Duration::from_secs(60), stream.read_to_end(&mut raw))
        .await
        .map_err(|_| format!("读取服务端响应超时: {method} {full_path}"))?
        .map_err(|e| format!("读取服务端响应失败: {e}"))?;

    let split_idx = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| "服务端返回了非法的 HTTP 响应（缺少头尾分隔符）".to_string())?;
    let header_bytes = &raw[..split_idx];
    let body_bytes = &raw[split_idx + 4..];

    let header_str = String::from_utf8_lossy(header_bytes);
    let mut lines = header_str.lines();
    let status_line = lines.next().unwrap_or("");
    let status_code: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(500);

    let is_chunked = lines.any(|line| {
        let lower = line.to_ascii_lowercase();
        lower.starts_with("transfer-encoding:") && lower.contains("chunked")
    });

    let decoded_body = if is_chunked {
        decode_chunked(body_bytes)?
    } else {
        body_bytes.to_vec()
    };

    let parsed_json: Value = serde_json::from_slice(&decoded_body).unwrap_or_else(|_| {
        Value::String(String::from_utf8_lossy(&decoded_body).trim().to_string())
    });

    if status_code >= 400 {
        let msg = parsed_json
            .pointer("/error/message")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .or_else(|| parsed_json.as_str().map(|s| s.to_string()))
            .unwrap_or_else(|| parsed_json.to_string());
        return Err(format!("HTTP {status_code}: {msg}"));
    }

    Ok(parsed_json)
}

fn decode_chunked(mut input: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    loop {
        let Some(pos) = input.windows(2).position(|w| w == b"\r\n") else {
            break;
        };
        let len_line = std::str::from_utf8(&input[..pos])
            .map_err(|e| format!("解析 chunked 长度失败: {e}"))?
            .split(';')
            .next()
            .unwrap_or("")
            .trim();
        let chunk_len = usize::from_str_radix(len_line, 16)
            .map_err(|e| format!("无效 chunked 十六进制长度 '{len_line}': {e}"))?;
        input = &input[pos + 2..];
        if chunk_len == 0 {
            break;
        }
        if input.len() < chunk_len {
            return Err("chunked 响应体被截断".to_string());
        }
        out.extend_from_slice(&input[..chunk_len]);
        input = &input[chunk_len..];
        if input.starts_with(b"\r\n") {
            input = &input[2..];
        }
    }
    Ok(out)
}
