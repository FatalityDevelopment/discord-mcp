//! Thin async client for the Discord REST API (v10).
//!
//! The upstream Java server kept a JDA gateway cache; this port talks to the
//! REST API directly, which keeps the process stateless and means nothing is
//! stale. It handles authentication, audit-log reasons, rate limits (HTTP 429)
//! and turns Discord's error bodies into [`Error::Api`].

use std::fmt::Write as _;
use std::time::Duration;

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use reqwest::{Method, StatusCode, header};
use serde_json::Value;

use crate::error::{Error, Result, invalid};

/// Default Discord REST API base URL.
pub const API_BASE: &str = "https://discord.com/api/v10";

/// How many times a rate-limited request is retried before giving up.
const MAX_RATE_LIMIT_RETRIES: u32 = 5;

/// Characters left as-is in path segments (RFC 3986 unreserved).
const SEGMENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

/// Percent-encodes one URL path or query component (emoji, names, …).
pub fn encode(component: &str) -> String {
    utf8_percent_encode(component, SEGMENT).to_string()
}

/// Discord REST client shared by all tools.
#[derive(Debug, Clone)]
pub struct Discord {
    http: reqwest::Client,
    token: String,
    api_base: String,
    default_guild_id: Option<String>,
}

impl Discord {
    /// Creates a client for a bot token and an optional default guild.
    pub fn new(token: impl Into<String>, default_guild_id: Option<String>) -> Result<Self> {
        let http = reqwest::Client::builder()
            .user_agent(concat!(
                "DiscordBot (https://github.com/SaseQ/discord-mcp, ",
                env!("CARGO_PKG_VERSION"),
                ")"
            ))
            .timeout(Duration::from_secs(30))
            .build()?;
        Ok(Self {
            http,
            token: token.into(),
            api_base: API_BASE.to_owned(),
            default_guild_id: default_guild_id.filter(|g| !g.trim().is_empty()),
        })
    }

    /// Points the client at another API base URL (used by tests).
    #[must_use]
    pub fn with_api_base(mut self, api_base: impl Into<String>) -> Self {
        self.api_base = api_base.into();
        self
    }

    /// The shared HTTP client, for requests outside the Discord API.
    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }

    /// Resolves the guild ID: the argument when given, else `DISCORD_GUILD_ID`.
    pub fn guild_id(&self, given: Option<&String>) -> Result<String> {
        crate::args::given(given)
            .map(str::to_owned)
            .or_else(|| self.default_guild_id.clone())
            .ok_or_else(|| invalid("guildId cannot be empty (pass it or set DISCORD_GUILD_ID)"))
    }

    /// `GET` a path such as `/guilds/123`.
    pub async fn get(&self, path: &str) -> Result<Value> {
        self.request(Method::GET, path, None, None).await
    }

    /// `POST` a JSON body.
    pub async fn post(&self, path: &str, body: &Value, reason: Option<&str>) -> Result<Value> {
        self.request(Method::POST, path, Some(body), reason).await
    }

    /// `PATCH` a JSON body.
    pub async fn patch(&self, path: &str, body: &Value, reason: Option<&str>) -> Result<Value> {
        self.request(Method::PATCH, path, Some(body), reason).await
    }

    /// `PUT`, with an optional JSON body.
    pub async fn put(
        &self,
        path: &str,
        body: Option<&Value>,
        reason: Option<&str>,
    ) -> Result<Value> {
        self.request(Method::PUT, path, body, reason).await
    }

    /// `DELETE` a path.
    pub async fn delete(&self, path: &str, reason: Option<&str>) -> Result<Value> {
        self.request(Method::DELETE, path, None, reason).await
    }

    /// Sends one API request, retrying on rate limits. Returns `Value::Null`
    /// for empty (204) responses.
    pub async fn request(
        &self,
        method: Method,
        path: &str,
        body: Option<&Value>,
        reason: Option<&str>,
    ) -> Result<Value> {
        let url = format!("{}{path}", self.api_base);
        let mut attempt = 0;
        loop {
            let mut req = self
                .http
                .request(method.clone(), &url)
                .header(header::AUTHORIZATION, format!("Bot {}", self.token));
            if let Some(reason) = reason.map(str::trim).filter(|r| !r.is_empty()) {
                req = req.header("X-Audit-Log-Reason", encode(reason));
            }
            if let Some(body) = body {
                req = req.json(body);
            }
            let response = req.send().await?;
            let status = response.status();
            if status == StatusCode::TOO_MANY_REQUESTS && attempt < MAX_RATE_LIMIT_RETRIES {
                attempt += 1;
                let wait = retry_after(response).await;
                tracing::warn!(?wait, path, "rate limited by Discord, retrying");
                tokio::time::sleep(wait).await;
                continue;
            }
            return read_response(status, response).await;
        }
    }

    /// Fetches every page of a list endpoint that pages with `after=<id>`,
    /// stopping after `max` items.
    pub async fn get_all_after(&self, path: &str, page: usize, max: usize) -> Result<Vec<Value>> {
        let sep = if path.contains('?') { '&' } else { '?' };
        let mut out: Vec<Value> = Vec::new();
        let mut after: Option<String> = None;
        loop {
            let mut url = format!("{path}{sep}limit={page}");
            if let Some(a) = &after {
                url.push_str("&after=");
                url.push_str(a);
            }
            let batch = into_array(self.get(&url).await?);
            let len = batch.len();
            after = batch.last().and_then(last_id);
            out.extend(batch);
            if len < page || out.len() >= max || after.is_none() {
                out.truncate(max);
                return Ok(out);
            }
        }
    }
}

/// The ID used as an `after` cursor: members and bans nest it under `user`.
fn last_id(item: &Value) -> Option<String> {
    str_field(item, "id")
        .or_else(|| item.get("user").and_then(|u| str_field(u, "id")))
        .map(str::to_owned)
}

async fn retry_after(response: reqwest::Response) -> Duration {
    let header_secs = response
        .headers()
        .get(header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<f64>().ok());
    let body_secs = response
        .json::<Value>()
        .await
        .ok()
        .and_then(|b| b.get("retry_after").and_then(Value::as_f64));
    let secs = body_secs.or(header_secs).unwrap_or(1.0).clamp(0.0, 60.0);
    Duration::from_secs_f64(secs)
}

async fn read_response(status: StatusCode, response: reqwest::Response) -> Result<Value> {
    let bytes = response.bytes().await?;
    if status.is_success() {
        if bytes.is_empty() {
            return Ok(Value::Null);
        }
        return serde_json::from_slice(&bytes).map_err(|e| Error::Api {
            status: status.as_u16(),
            code: None,
            message: format!("invalid JSON in response: {e}"),
        });
    }
    let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    let mut message = body.get("message").and_then(Value::as_str).map_or_else(
        || status.canonical_reason().unwrap_or("error").to_owned(),
        str::to_owned,
    );
    if let Some(errors) = body.get("errors") {
        let _ = write!(message, " {errors}");
    }
    Err(Error::Api {
        status: status.as_u16(),
        code: body.get("code").and_then(Value::as_u64),
        message,
    })
}

/// Turns a JSON array response into a `Vec`, anything else into an empty one.
pub fn into_array(value: Value) -> Vec<Value> {
    match value {
        Value::Array(items) => items,
        _ => Vec::new(),
    }
}

/// Reads a string field, `None` when absent or not a string.
pub fn str_field<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

/// Reads a string field, or `""`.
pub fn s<'a>(value: &'a Value, key: &str) -> &'a str {
    str_field(value, key).unwrap_or("")
}

/// Reads an integer field, or 0.
pub fn n(value: &Value, key: &str) -> i64 {
    value.get(key).and_then(Value::as_i64).unwrap_or(0)
}

/// Reads a bool field, or `false`.
pub fn b(value: &Value, key: &str) -> bool {
    value.get(key).and_then(Value::as_bool).unwrap_or(false)
}
