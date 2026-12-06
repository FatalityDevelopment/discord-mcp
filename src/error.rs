//! Error type shared by the Discord client and the MCP tools.
//!
//! Every failure a tool can hit (a bad argument, an object that does not
//! exist, a Discord API error) is turned into an MCP tool error whose text the
//! client can read, rather than a protocol error the client would hide.

use rmcp::handler::server::tool::IntoCallToolResult;
use rmcp::model::{CallToolResponse, CallToolResult, ContentBlock};

/// Result alias used throughout the crate.
pub type Result<T> = std::result::Result<T, Error>;

/// Everything that can go wrong while serving a tool call.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A tool argument was missing or malformed.
    #[error("{0}")]
    InvalidArgument(String),
    /// The requested Discord object does not exist (or the bot cannot see it).
    #[error("{0}")]
    NotFound(String),
    /// Discord answered with an error status.
    #[error("Discord API error (HTTP {status}{code}): {message}", code = .code.map(|c| format!(", code {c}")).unwrap_or_default())]
    Api {
        /// HTTP status code.
        status: u16,
        /// Discord's JSON error code, when present.
        code: Option<u64>,
        /// Discord's error message.
        message: String,
    },
    /// The HTTP request itself failed (network, TLS, timeout, bad JSON).
    #[error("request to Discord failed: {0}")]
    Http(reqwest::Error),
}

impl From<reqwest::Error> for Error {
    fn from(error: reqwest::Error) -> Self {
        // Webhook URLs carry a secret token, so never echo request URLs.
        Self::Http(error.without_url())
    }
}

/// Shorthand for [`Error::InvalidArgument`].
pub fn invalid(message: impl Into<String>) -> Error {
    Error::InvalidArgument(message.into())
}

/// Shorthand for [`Error::NotFound`].
pub fn not_found(message: impl Into<String>) -> Error {
    Error::NotFound(message.into())
}

impl IntoCallToolResult for Error {
    fn into_call_tool_result(self) -> std::result::Result<CallToolResponse, rmcp::ErrorData> {
        Ok(CallToolResult::error(vec![ContentBlock::text(self.to_string())]).into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_error_message_includes_code_only_when_present() {
        let with_code = Error::Api {
            status: 403,
            code: Some(50013),
            message: "Missing Permissions".into(),
        };
        assert_eq!(
            with_code.to_string(),
            "Discord API error (HTTP 403, code 50013): Missing Permissions"
        );
        let without = Error::Api {
            status: 500,
            code: None,
            message: "oops".into(),
        };
        assert_eq!(without.to_string(), "Discord API error (HTTP 500): oops");
    }
}
