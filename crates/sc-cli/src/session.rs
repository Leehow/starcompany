//! Persistent local session state (`~/.starcompany/cli_session.json`) so headless Agents
//! and terminal players can chain commands without repeating `--room` and `--token`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CliSession {
    #[serde(default)]
    pub server: Option<String>,
    #[serde(default)]
    pub room_id: Option<String>,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub token: Option<String>,
    #[serde(default)]
    pub lord_token: Option<String>,
    #[serde(default)]
    pub corp_token: Option<String>,
}

pub fn default_session_path() -> PathBuf {
    if let Ok(custom) = std::env::var("SC_CLI_SESSION") {
        if !custom.trim().is_empty() {
            return PathBuf::from(custom);
        }
    }
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home)
        .join(".starcompany")
        .join("cli_session.json")
}

pub fn load_session(path: &Path) -> CliSession {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<CliSession>(&s).ok())
        .unwrap_or_default()
}

pub fn save_session(path: &Path, session: &CliSession) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("创建会话目录失败 ({}): {e}", parent.display()))?;
    }
    let text = serde_json::to_string_pretty(session)
        .map_err(|e| format!("序列化会话文件失败: {e}"))?;
    std::fs::write(path, text)
        .map_err(|e| format!("写入会话文件失败 ({}): {e}", path.display()))
}

#[derive(Debug, Clone)]
pub struct ResolvedAuth {
    pub server: String,
    pub room_id: String,
    pub token: String,
}

impl CliSession {
    pub fn resolve(
        &self,
        server_override: Option<&str>,
        room_override: Option<&str>,
        role_override: Option<&str>,
        token_override: Option<&str>,
    ) -> Result<ResolvedAuth, String> {
        let env_nonempty = |k: &str| std::env::var(k).ok().filter(|s| !s.trim().is_empty());
        let server = server_override
            .map(str::to_string)
            .or_else(|| env_nonempty("SC_SERVER"))
            .or_else(|| self.server.clone())
            .unwrap_or_else(|| "http://127.0.0.1:8765".to_string());
        let room_id = room_override
            .map(str::to_string)
            .or_else(|| env_nonempty("SC_ROOM"))
            .or_else(|| self.room_id.clone())
            .ok_or_else(|| {
                "尚未绑定房间。请先运行 `sc-cli room create`、`sc-cli room attach <room_id> --role lord|corp` 或传入 `--room`".to_string()
            })?;
        let role = role_override
            .map(|s| s.trim().to_ascii_lowercase())
            .or_else(|| env_nonempty("SC_ROLE").map(|s| s.trim().to_ascii_lowercase()))
            .or_else(|| self.role.clone())
            .unwrap_or_else(|| "lord".to_string());

        let token = token_override
            .map(str::to_string)
            .or_else(|| env_nonempty("SC_TOKEN"))
            .or_else(|| {
                if role == "lord" {
                    self.lord_token.clone()
                } else if role == "corp" {
                    self.corp_token.clone()
                } else {
                    None
                }
            })
            .or_else(|| self.token.clone())
            .ok_or_else(|| {
                format!(
                    "缺少房间 {room_id} ({role}) 的席位令牌。请运行 `sc-cli room attach {room_id} --role {role}` 或传入 `--token`"
                )
            })?;

        Ok(ResolvedAuth {
            server,
            room_id,
            token,
        })
    }
}
