//! Runtime configuration read from environment variables.

use crate::error::{Result, invalid};

/// Which MCP transport to serve.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transport {
    /// JSON-RPC over stdin/stdout; one process per client session.
    Stdio,
    /// Streamable HTTP; one long-running server shared by many clients.
    Http,
}

/// Server configuration.
#[derive(Clone)]
pub struct Config {
    /// Discord bot token (`DISCORD_TOKEN`).
    pub token: String,
    /// Default guild used when a tool's `guildId` is omitted (`DISCORD_GUILD_ID`).
    pub default_guild_id: Option<String>,
    /// Transport (`MCP_TRANSPORT=stdio|http`; `SPRING_PROFILES_ACTIVE=http`
    /// from the Java server is still honoured).
    pub transport: Transport,
    /// HTTP bind address (`MCP_HOST`, default `127.0.0.1`).
    pub host: String,
    /// HTTP port (`MCP_PORT` or `PORT`, default 8085).
    pub port: u16,
    /// Extra `Host` header values accepted by the HTTP transport
    /// (`MCP_ALLOWED_HOSTS`, comma-separated; `*` accepts any).
    pub allowed_hosts: Vec<String>,
    /// The only folder files may be uploaded from (`DISCORD_UPLOAD_DIR`);
    /// uploads are off when unset.
    pub upload_dir: Option<std::path::PathBuf>,
}

impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The token is a secret: never print it.
        f.debug_struct("Config")
            .field("token", &"<redacted>")
            .field("default_guild_id", &self.default_guild_id)
            .field("transport", &self.transport)
            .field("host", &self.host)
            .field("port", &self.port)
            .field("allowed_hosts", &self.allowed_hosts)
            .field("upload_dir", &self.upload_dir)
            .finish()
    }
}

impl Config {
    /// Reads the configuration from the process environment.
    pub fn from_env() -> Result<Self> {
        Self::from_lookup(|key| std::env::var(key).ok())
    }

    /// Reads the configuration through `lookup` (testable without touching
    /// the real environment).
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self> {
        let var = |key: &str| {
            lookup(key)
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty())
        };
        let token = var("DISCORD_TOKEN")
            .map(|t| t.trim_matches('"').trim_matches('\'').to_owned())
            .ok_or_else(|| {
                invalid("The environment variable DISCORD_TOKEN is not set. Please set it to run the server.")
            })?;
        let transport = match var("MCP_TRANSPORT").as_deref().map(str::to_ascii_lowercase) {
            Some(t) if t == "http" => Transport::Http,
            Some(t) if t == "stdio" => Transport::Stdio,
            Some(other) => {
                return Err(invalid(format!(
                    "MCP_TRANSPORT must be stdio or http, got {other:?}"
                )));
            }
            None if var("SPRING_PROFILES_ACTIVE")
                .is_some_and(|p| p.split(',').any(|p| p.trim() == "http")) =>
            {
                Transport::Http
            }
            None => Transport::Stdio,
        };
        let port = match var("MCP_PORT").or_else(|| var("PORT")) {
            Some(p) => p
                .parse()
                .map_err(|_| invalid(format!("invalid port {p:?}")))?,
            None => 8085,
        };
        Ok(Self {
            token,
            default_guild_id: var("DISCORD_GUILD_ID"),
            transport,
            host: var("MCP_HOST").unwrap_or_else(|| "127.0.0.1".to_owned()),
            port,
            allowed_hosts: var("MCP_ALLOWED_HOSTS")
                .map(|h| crate::args::csv(&h))
                .unwrap_or_default(),
            upload_dir: var("DISCORD_UPLOAD_DIR").map(std::path::PathBuf::from),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn config(vars: &[(&str, &str)]) -> Result<Config> {
        let map: HashMap<String, String> = vars
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        Config::from_lookup(|k| map.get(k).cloned())
    }

    #[test]
    fn token_is_required() {
        assert!(config(&[]).is_err());
    }

    #[test]
    fn defaults_to_stdio_on_8085() {
        let c = config(&[("DISCORD_TOKEN", "\"abc\"")]).unwrap();
        assert_eq!(c.token, "abc");
        assert_eq!(c.transport, Transport::Stdio);
        assert_eq!(c.port, 8085);
        assert_eq!(c.default_guild_id, None);
        assert!(!format!("{c:?}").contains("abc"));
    }

    #[test]
    fn spring_profile_selects_http() {
        let c = config(&[("DISCORD_TOKEN", "t"), ("SPRING_PROFILES_ACTIVE", "http")]).unwrap();
        assert_eq!(c.transport, Transport::Http);
        let c = config(&[
            ("DISCORD_TOKEN", "t"),
            ("MCP_TRANSPORT", "stdio"),
            ("SPRING_PROFILES_ACTIVE", "http"),
        ])
        .unwrap();
        assert_eq!(c.transport, Transport::Stdio);
        assert!(config(&[("DISCORD_TOKEN", "t"), ("MCP_TRANSPORT", "ws")]).is_err());
    }
}
