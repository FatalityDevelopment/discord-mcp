//! Thin async client for the Discord REST API (v10).
//!
//! The upstream Java server kept a JDA gateway cache; this port talks to the
//! REST API directly, which keeps the process stateless and means nothing is
//! stale. It handles authentication, audit-log reasons, rate limits (HTTP 429)
//! and turns Discord's error bodies into [`Error::Api`].

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use reqwest::{Method, StatusCode, header};
use serde_json::Value;

use crate::error::{Error, Result, invalid};

/// Default Discord REST API base URL.
pub const API_BASE: &str = "https://discord.com/api/v10";

/// How many times a rate-limited request is retried before giving up.
const MAX_RATE_LIMIT_RETRIES: u32 = 5;

/// Most files Discord accepts on one message.
pub const MAX_FILES: usize = 10;
/// Largest file accepted for upload (Discord's limit for servers without boosts).
pub const MAX_FILE_BYTES: u64 = 10 * 1024 * 1024;

/// A local file to attach to a message.
#[derive(Debug, Clone)]
pub struct Upload {
    /// File name shown in Discord.
    pub filename: String,
    /// File contents.
    pub bytes: Vec<u8>,
}

/// A request body: JSON, or JSON plus attached files (multipart).
#[derive(Clone, Copy)]
enum Payload<'a> {
    None,
    Json(&'a Value),
    Files(&'a Value, &'a [Upload]),
}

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
    upload_dir: Option<PathBuf>,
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
            upload_dir: None,
        })
    }

    /// Allows file uploads from this folder (`DISCORD_UPLOAD_DIR`). Without
    /// one, tools refuse to attach files, so a client cannot send arbitrary
    /// local files to Discord.
    #[must_use]
    pub fn with_upload_dir(mut self, dir: Option<PathBuf>) -> Self {
        self.upload_dir = dir;
        self
    }

    /// Reads comma-separated file paths for upload. Relative paths are
    /// resolved against the upload folder, and every file must lie inside it.
    pub async fn read_uploads(&self, paths: &str) -> Result<Vec<Upload>> {
        let dir = self.upload_dir.as_deref().ok_or_else(|| {
            invalid("File uploads are off: set DISCORD_UPLOAD_DIR to the folder files may be uploaded from")
        })?;
        let root = tokio::fs::canonicalize(dir).await.map_err(|e| {
            invalid(format!(
                "DISCORD_UPLOAD_DIR {} cannot be opened: {e}",
                dir.display()
            ))
        })?;
        let list = crate::args::csv(paths);
        if list.len() > MAX_FILES {
            return Err(invalid(format!(
                "At most {MAX_FILES} files can be attached to one message"
            )));
        }
        let mut out = Vec::with_capacity(list.len());
        for given in &list {
            let path = resolve_upload(&root, Path::new(given)).await?;
            let size = tokio::fs::metadata(&path)
                .await
                .map_err(|e| invalid(format!("{given}: {e}")))?
                .len();
            if size > MAX_FILE_BYTES {
                return Err(invalid(format!(
                    "{given} is {size} bytes; the limit is {MAX_FILE_BYTES}"
                )));
            }
            let bytes = tokio::fs::read(&path)
                .await
                .map_err(|e| invalid(format!("{given}: {e}")))?;
            let filename = path
                .file_name()
                .map_or_else(|| "file".to_owned(), |n| n.to_string_lossy().into_owned());
            out.push(Upload { filename, bytes });
        }
        Ok(out)
    }

    /// `POST` a JSON body with files attached (`multipart/form-data`). The
    /// payload gets an `attachments` list naming the files in order.
    pub async fn post_files(
        &self,
        path: &str,
        payload: &Value,
        files: &[Upload],
        reason: Option<&str>,
    ) -> Result<Value> {
        let payload = with_attachments(payload, files);
        self.send(Method::POST, path, Payload::Files(&payload, files), reason)
            .await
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
        let payload = body.map_or(Payload::None, Payload::Json);
        self.send(method, path, payload, reason).await
    }

    async fn send(
        &self,
        method: Method,
        path: &str,
        payload: Payload<'_>,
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
            match payload {
                Payload::None => {}
                Payload::Json(body) => req = req.json(body),
                // A form is consumed by the request, so it is rebuilt on every retry.
                Payload::Files(body, files) => req = req.multipart(form(body, files)?),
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

/// Resolves an upload path against the upload folder and checks that it stays
/// inside it (no `..` or symlink escapes).
async fn resolve_upload(root: &Path, given: &Path) -> Result<PathBuf> {
    let joined = if given.is_absolute() {
        given.to_path_buf()
    } else {
        root.join(given)
    };
    let path = tokio::fs::canonicalize(&joined)
        .await
        .map_err(|e| invalid(format!("{}: {e}", given.display())))?;
    if !path.starts_with(root) {
        return Err(invalid(format!(
            "{} is outside DISCORD_UPLOAD_DIR",
            given.display()
        )));
    }
    if !path.is_file() {
        return Err(invalid(format!("{} is not a file", given.display())));
    }
    Ok(path)
}

/// Adds Discord's `attachments` list (one entry per file, in order) to a
/// payload: inside its `message` object when it has one (a forum post),
/// otherwise at the top level.
fn with_attachments(payload: &Value, files: &[Upload]) -> Value {
    let mut payload = payload.clone();
    let list: Vec<Value> = files
        .iter()
        .enumerate()
        .map(|(i, f)| serde_json::json!({ "id": i, "filename": f.filename }))
        .collect();
    let target = if payload.get("message").is_some_and(Value::is_object) {
        payload.get_mut("message")
    } else {
        Some(&mut payload)
    };
    if let Some(Value::Object(map)) = target {
        map.insert("attachments".to_owned(), Value::Array(list));
    }
    payload
}

/// Builds the multipart form: `payload_json`, then `files[i]`.
fn form(payload: &Value, files: &[Upload]) -> Result<reqwest::multipart::Form> {
    let json = reqwest::multipart::Part::text(payload.to_string()).mime_str("application/json")?;
    let mut form = reqwest::multipart::Form::new().part("payload_json", json);
    for (i, f) in files.iter().enumerate() {
        let part = reqwest::multipart::Part::bytes(f.bytes.clone()).file_name(f.filename.clone());
        form = form.part(format!("files[{i}]"), part);
    }
    Ok(form)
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

#[cfg(test)]
mod upload_tests {
    // Test helpers: a failed unwrap is a failed test.
    #![allow(clippy::unwrap_used)]

    use super::*;
    use serde_json::json;

    /// A fresh folder under the system temp dir, removed when dropped.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("discord-mcp-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("inside")).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn client(dir: Option<PathBuf>) -> Discord {
        Discord::new("t", None).unwrap().with_upload_dir(dir)
    }

    #[tokio::test]
    async fn uploads_are_off_without_a_folder() {
        let err = client(None).read_uploads("a.png").await.unwrap_err();
        assert!(err.to_string().contains("DISCORD_UPLOAD_DIR"), "{err}");
    }

    #[tokio::test]
    async fn uploads_resolve_inside_the_folder_only() {
        let tmp = TempDir::new("uploads");
        let root = tmp.0.join("inside");
        std::fs::write(root.join("shot.png"), b"png").unwrap();
        std::fs::write(tmp.0.join("secret.txt"), b"no").unwrap();
        let discord = client(Some(root.clone()));

        let files = discord.read_uploads("shot.png").await.unwrap();
        assert_eq!(files[0].filename, "shot.png");
        assert_eq!(files[0].bytes, b"png");
        let absolute = root.join("shot.png").display().to_string();
        assert_eq!(discord.read_uploads(&absolute).await.unwrap().len(), 1);

        for escape in [
            "../secret.txt".to_owned(),
            tmp.0.join("secret.txt").display().to_string(),
        ] {
            let err = discord.read_uploads(&escape).await.unwrap_err();
            assert!(err.to_string().contains("outside"), "{escape}: {err}");
        }
        assert!(discord.read_uploads("missing.png").await.is_err());
        let many = ["shot.png"; MAX_FILES + 1].join(",");
        assert!(discord.read_uploads(&many).await.is_err());
    }

    #[test]
    fn attachments_go_in_the_message_of_a_forum_post() {
        let files = [Upload {
            filename: "a.png".into(),
            bytes: vec![],
        }];
        let plain = with_attachments(&json!({ "content": "hi" }), &files);
        assert_eq!(
            plain["attachments"],
            json!([{ "id": 0, "filename": "a.png" }])
        );
        let post = with_attachments(
            &json!({ "name": "t", "message": { "content": "hi" } }),
            &files,
        );
        assert_eq!(post["message"]["attachments"][0]["filename"], "a.png");
        assert!(post.get("attachments").is_none());
    }
}
