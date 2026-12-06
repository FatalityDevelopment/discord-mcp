//! A Model Context Protocol (MCP) server for the Discord API.
//!
//! A Rust port of [SaseQ/discord-mcp](https://github.com/SaseQ/discord-mcp):
//! it exposes the same tools (messages, channels, roles, moderation, threads,
//! forums, events, invites, emojis, webhooks, …) to MCP clients over stdio or
//! streamable HTTP, talking to Discord through its REST API.

pub mod args;
pub mod config;
pub mod discord;
pub mod error;
pub mod model;
pub mod server;
mod tools;

pub use config::{Config, Transport};
pub use discord::Discord;
pub use error::{Error, Result};
pub use server::DiscordMcp;
