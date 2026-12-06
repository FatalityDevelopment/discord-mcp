//! MCP tools, one module per Discord area. Tool names and parameter names
//! match the upstream Java server so existing clients keep working.

// Doc comments on argument fields become the JSON-schema descriptions shown
// to MCP clients; they are prose for an LLM, not rustdoc, so keep them plain.
#![allow(clippy::doc_markdown)]

mod category;
mod channel;
mod emoji;
mod event;
mod forum;
mod invite;
mod message;
mod moderation;
mod permission;
mod role;
mod server_info;
mod thread;
mod user;
mod voice;
mod webhook;

use schemars::JsonSchema;
use serde::Deserialize;

/// Arguments for tools that only take an optional guild.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GuildArgs {
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    pub guild_id: Option<String>,
}
