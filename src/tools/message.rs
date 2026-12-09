//! Channel and thread messages: send, edit, delete, read, search, reactions,
//! attachments and replies.

use rmcp::{handler::server::wrapper::Parameters, tool, tool_router};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use std::fmt::Write as _;

use crate::args::{given, in_range, required};
use crate::discord::{Discord, encode, into_array, s, str_field};
use crate::error::{Result, invalid, not_found};
use crate::model::{
    attachment_summary, format_message, format_messages, jump_url, reaction_emoji, replied_to_id,
};
use crate::server::DiscordMcp;

/// Most messages Discord returns per history request.
const PAGE: i64 = 100;
/// Default and maximum number of messages scanned by search tools.
const SCAN_DEFAULT: i64 = 500;
const SCAN_MAX: i64 = 1000;

/// A history cursor: at most one of before/after/around.
pub(super) enum Cursor<'a> {
    Latest,
    Before(&'a str),
    After(&'a str),
    Around(&'a str),
}

impl<'a> Cursor<'a> {
    /// Validates that at most one cursor is given.
    pub(super) fn from_args(
        before: Option<&'a String>,
        after: Option<&'a String>,
        around: Option<&'a String>,
    ) -> Result<Self> {
        let cursors = [
            given(before).map(Cursor::Before),
            given(after).map(Cursor::After),
            given(around).map(Cursor::Around),
        ];
        let mut provided = cursors.into_iter().flatten();
        let first = provided.next();
        if provided.next().is_some() {
            return Err(invalid(
                "before, after, and around are mutually exclusive; provide only one",
            ));
        }
        Ok(first.unwrap_or(Cursor::Latest))
    }

    fn query(&self) -> String {
        match self {
            Cursor::Latest => String::new(),
            Cursor::Before(id) => format!("&before={id}"),
            Cursor::After(id) => format!("&after={id}"),
            Cursor::Around(id) => format!("&around={id}"),
        }
    }
}

/// Fetches up to 100 messages of a channel.
pub(super) async fn history(
    discord: &Discord,
    channel_id: &str,
    limit: i64,
    cursor: &Cursor<'_>,
) -> Result<Vec<Value>> {
    let path = format!(
        "/channels/{channel_id}/messages?limit={limit}{}",
        cursor.query()
    );
    Ok(into_array(discord.get(&path).await?))
}

/// Parses `count` for history reads (1-100, default 100).
pub(super) fn message_limit(count: Option<i64>) -> Result<i64> {
    Ok(in_range(count, "count", 1, PAGE)?.unwrap_or(PAGE))
}

fn scan_limit(max: Option<i64>) -> Result<i64> {
    Ok(in_range(max, "maxMessages", 1, SCAN_MAX)?.unwrap_or(SCAN_DEFAULT))
}

/// Guild of a channel (`None` for DMs), used to build jump URLs.
async fn channel_guild(discord: &Discord, channel_id: &str) -> Result<Option<String>> {
    let channel = discord.get(&format!("/channels/{channel_id}")).await?;
    Ok(str_field(&channel, "guild_id").map(str::to_owned))
}

/// `send_message` / `send_private_message` body.
pub(super) fn content_body(content: &str) -> Value {
    json!({ "content": content })
}

/// Arguments: channel and message content.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SendArgs {
    /// Discord channel ID
    #[serde(deserialize_with = "crate::args::string")]
    channel_id: String,
    /// Message content
    message: String,
    /// Optional comma-separated local files to attach (up to 10). Uploads must be
    /// enabled with DISCORD_UPLOAD_DIR; relative paths resolve inside it.
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    files: Option<String>,
}

/// Arguments: channel, message and new content.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct EditArgs {
    /// Discord channel ID
    #[serde(deserialize_with = "crate::args::string")]
    channel_id: String,
    /// Specific message ID
    #[serde(deserialize_with = "crate::args::string")]
    message_id: String,
    /// New message content
    new_message: String,
}

/// Arguments for `set_message_image`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SetMessageImageArgs {
    /// Discord channel or thread ID
    #[serde(deserialize_with = "crate::args::string")]
    channel_id: String,
    /// Message ID (for a forum post's first message, the post ID)
    #[serde(deserialize_with = "crate::args::string")]
    message_id: String,
    /// http(s) URL of the image; empty string removes the image embed
    image_url: String,
    /// Optional embed accent colour as hex, e.g. 2B5DAE
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    color: Option<String>,
}

/// Arguments: channel and message.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MessageRefArgs {
    /// Discord channel or thread ID
    #[serde(deserialize_with = "crate::args::string")]
    channel_id: String,
    /// Discord message ID
    #[serde(deserialize_with = "crate::args::string")]
    message_id: String,
}

/// Arguments for `read_messages`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReadArgs {
    /// Discord channel ID
    #[serde(deserialize_with = "crate::args::string")]
    channel_id: String,
    /// Number of messages to retrieve (1-100)
    #[serde(default, deserialize_with = "crate::args::opt_i64")]
    count: Option<i64>,
    /// Message ID to fetch messages before this message
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    before: Option<String>,
    /// Message ID to fetch messages after this message
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    after: Option<String>,
    /// Message ID to fetch messages around this message
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    around: Option<String>,
}

/// Arguments for `search_messages`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SearchArgs {
    /// Discord channel or thread ID
    #[serde(deserialize_with = "crate::args::string")]
    channel_id: String,
    /// Text to search for (case-insensitive)
    search_text: String,
    /// Maximum number of recent messages to scan (1-1000, default 500)
    #[serde(default, deserialize_with = "crate::args::opt_i64")]
    max_messages: Option<i64>,
}

/// Arguments for reaction tools.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReactionArgs {
    /// Discord channel ID
    #[serde(deserialize_with = "crate::args::string")]
    channel_id: String,
    /// Discord message ID
    #[serde(deserialize_with = "crate::args::string")]
    message_id: String,
    /// Emoji (Unicode, or custom as <:name:id> or name:id)
    emoji: String,
}

/// Arguments for `get_attachment`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AttachmentArgs {
    /// Discord channel ID
    #[serde(deserialize_with = "crate::args::string")]
    channel_id: String,
    /// Discord message ID
    #[serde(deserialize_with = "crate::args::string")]
    message_id: String,
    /// Specific attachment ID (omit to get all attachments)
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    attachment_id: Option<String>,
}

/// Arguments for `get_message_replies`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RepliesArgs {
    /// Discord channel or thread ID
    #[serde(deserialize_with = "crate::args::string")]
    channel_id: String,
    /// ID of the message to find replies for
    #[serde(deserialize_with = "crate::args::string")]
    message_id: String,
    /// Maximum number of messages after the target to scan (1-1000, default 500)
    #[serde(default, deserialize_with = "crate::args::opt_i64")]
    max_messages: Option<i64>,
}

#[tool_router(router = message_router, vis = "pub(crate)")]
impl DiscordMcp {
    #[tool(
        description = "Send a message to a specific channel, optionally with local files attached (needs DISCORD_UPLOAD_DIR)"
    )]
    async fn send_message(&self, Parameters(a): Parameters<SendArgs>) -> Result<String> {
        let channel = required(&a.channel_id, "channelId")?;
        required(&a.message, "message")?;
        let path = format!("/channels/{channel}/messages");
        let sent = match given(a.files.as_ref()) {
            Some(files) => {
                let files = self.discord.read_uploads(files).await?;
                self.discord
                    .post_files(&path, &content_body(&a.message), &files, None)
                    .await?
            }
            None => {
                self.discord
                    .post(&path, &content_body(&a.message), None)
                    .await?
            }
        };
        let guild = channel_guild(&self.discord, channel).await?;
        Ok(format!(
            "Message sent successfully. Message link: {}",
            jump_url(guild.as_deref(), channel, s(&sent, "id"))
        ))
    }

    #[tool(description = "Edit a message from a specific channel")]
    async fn edit_message(&self, Parameters(a): Parameters<EditArgs>) -> Result<String> {
        let channel = required(&a.channel_id, "channelId")?;
        let message = required(&a.message_id, "messageId")?;
        required(&a.new_message, "newMessage")?;
        self.discord
            .patch(
                &format!("/channels/{channel}/messages/{message}"),
                &content_body(&a.new_message),
                None,
            )
            .await?;
        let guild = channel_guild(&self.discord, channel).await?;
        Ok(format!(
            "Message edited successfully. Message link: {}",
            jump_url(guild.as_deref(), channel, message)
        ))
    }

    #[tool(
        description = "Show an image (such as box art) on one of the bot's messages as an embed, leaving the message text unchanged. An empty imageUrl removes the embeds"
    )]
    async fn set_message_image(
        &self,
        Parameters(a): Parameters<SetMessageImageArgs>,
    ) -> Result<String> {
        let channel = required(&a.channel_id, "channelId")?;
        let message = required(&a.message_id, "messageId")?;
        let url = a.image_url.trim();
        let embeds = if url.is_empty() {
            json!([])
        } else {
            if !(url.starts_with("https://") || url.starts_with("http://")) {
                return Err(invalid("imageUrl must be an http(s) URL"));
            }
            let mut embed = json!({ "image": { "url": url } });
            if let Some(hex) = given(a.color.as_ref()) {
                embed["color"] = json!(embed_color(hex)?);
            }
            json!([embed])
        };
        self.discord
            .patch(
                &format!("/channels/{channel}/messages/{message}"),
                &json!({ "embeds": embeds }),
                None,
            )
            .await?;
        let guild = channel_guild(&self.discord, channel).await?;
        Ok(format!(
            "Message image {}. Message link: {}",
            if url.is_empty() { "removed" } else { "set" },
            jump_url(guild.as_deref(), channel, message)
        ))
    }

    #[tool(description = "Delete a message from a specific channel")]
    async fn delete_message(&self, Parameters(a): Parameters<MessageRefArgs>) -> Result<String> {
        let channel = required(&a.channel_id, "channelId")?;
        let message = required(&a.message_id, "messageId")?;
        self.discord
            .delete(&format!("/channels/{channel}/messages/{message}"), None)
            .await?;
        Ok("Message deleted successfully".to_owned())
    }

    #[tool(
        description = "Read message history from a specific channel, optionally paginated with before/after/around. Includes author IDs, reply markers and attachment metadata"
    )]
    async fn read_messages(&self, Parameters(a): Parameters<ReadArgs>) -> Result<String> {
        let channel = required(&a.channel_id, "channelId")?;
        let limit = message_limit(a.count)?;
        let cursor = Cursor::from_args(a.before.as_ref(), a.after.as_ref(), a.around.as_ref())?;
        let messages = history(&self.discord, channel, limit, &cursor).await?;
        Ok(format!(
            "**Retrieved {} messages:** \n{}",
            messages.len(),
            format_messages(&messages)
        ))
    }

    #[tool(
        description = "Search the most recent messages of a channel or thread for text (case-insensitive). Scans up to maxMessages messages from newest to oldest (default 500, max 1000); it is not a server-side search"
    )]
    async fn search_messages(&self, Parameters(a): Parameters<SearchArgs>) -> Result<String> {
        let channel = required(&a.channel_id, "channelId")?;
        let text = required(&a.search_text, "searchText")?;
        let max = scan_limit(a.max_messages)?;
        let needle = text.to_lowercase();
        let mut matches = Vec::new();
        let mut scanned = 0i64;
        let mut oldest: Option<String> = None;
        let mut reached_start = false;
        while scanned < max {
            let cursor = oldest.as_deref().map_or(Cursor::Latest, Cursor::Before);
            let batch = history(&self.discord, channel, PAGE.min(max - scanned), &cursor).await?;
            if batch.is_empty() {
                reached_start = true;
                break;
            }
            scanned += i64::try_from(batch.len()).unwrap_or(PAGE);
            oldest = batch.last().map(|m| s(m, "id").to_owned());
            matches.extend(
                batch
                    .into_iter()
                    .filter(|m| s(m, "content").to_lowercase().contains(&needle)),
            );
        }
        if !reached_start {
            // The limit was hit exactly: probe one older message.
            let cursor = oldest.as_deref().map_or(Cursor::Latest, Cursor::Before);
            reached_start = history(&self.discord, channel, 1, &cursor)
                .await?
                .is_empty();
        }
        let coverage = if reached_start {
            "the whole history was scanned"
        } else {
            "older messages were not scanned"
        };
        if matches.is_empty() {
            return Ok(format!(
                "No messages found containing \"{text}\" (scanned {scanned} messages, {coverage})."
            ));
        }
        Ok(format!(
            "**Found {} messages containing \"{text}\" (scanned {scanned} messages, {coverage}):**\n{}",
            matches.len(),
            format_messages(&matches)
        ))
    }

    #[tool(description = "Add a reaction (emoji) to a specific message")]
    async fn add_reaction(&self, Parameters(a): Parameters<ReactionArgs>) -> Result<String> {
        let (channel, message, emoji) = reaction_parts(&a)?;
        self.discord
            .put(
                &format!("/channels/{channel}/messages/{message}/reactions/{emoji}/@me"),
                None,
                None,
            )
            .await?;
        let guild = channel_guild(&self.discord, channel).await?;
        Ok(format!(
            "Added reaction successfully. Message link: {}",
            jump_url(guild.as_deref(), channel, message)
        ))
    }

    #[tool(description = "Remove a specified reaction (emoji) from a message")]
    async fn remove_reaction(&self, Parameters(a): Parameters<ReactionArgs>) -> Result<String> {
        let (channel, message, emoji) = reaction_parts(&a)?;
        self.discord
            .delete(
                &format!("/channels/{channel}/messages/{message}/reactions/{emoji}/@me"),
                None,
            )
            .await?;
        let guild = channel_guild(&self.discord, channel).await?;
        Ok(format!(
            "Removed reaction successfully. Message link: {}",
            jump_url(guild.as_deref(), channel, message)
        ))
    }

    #[tool(
        description = "Get attachment metadata (filename, size, content type, URLs) from a specific message. Returns info only, does not download files."
    )]
    async fn get_attachment(&self, Parameters(a): Parameters<AttachmentArgs>) -> Result<String> {
        let channel = required(&a.channel_id, "channelId")?;
        let message_id = required(&a.message_id, "messageId")?;
        let message = self
            .discord
            .get(&format!("/channels/{channel}/messages/{message_id}"))
            .await?;
        let attachments = message
            .get("attachments")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if attachments.is_empty() {
            return Ok("This message has no attachments.".to_owned());
        }
        let detail = |a: &Value| {
            format!(
                "- {}\n  Proxy URL: {}",
                attachment_summary(a),
                s(a, "proxy_url")
            )
        };
        if let Some(id) = given(a.attachment_id.as_ref()) {
            let found = attachments
                .iter()
                .find(|x| s(x, "id") == id)
                .ok_or_else(|| not_found("Attachment not found by attachmentId"))?;
            return Ok(detail(found));
        }
        let list: Vec<String> = attachments.iter().map(detail).collect();
        Ok(format!(
            "**Found {} attachment(s):**\n{}",
            attachments.len(),
            list.join("\n")
        ))
    }

    #[tool(
        description = "Get a single message by ID, in the same format as read_messages. If the message is a reply, the message it replies to is included"
    )]
    async fn get_message(&self, Parameters(a): Parameters<MessageRefArgs>) -> Result<String> {
        let channel = required(&a.channel_id, "channelId")?;
        let message_id = required(&a.message_id, "messageId")?;
        let message = self
            .discord
            .get(&format!("/channels/{channel}/messages/{message_id}"))
            .await?;
        let guild = channel_guild(&self.discord, channel).await?;
        let mut out = format_message(&message);
        out.push_str("\n  Jump URL: ");
        out.push_str(&jump_url(guild.as_deref(), channel, message_id));
        if let Some(parent) = replied_to_id(&message) {
            match message.get("referenced_message").filter(|r| !r.is_null()) {
                Some(referenced) => {
                    out.push_str("\n  Replying to: ");
                    out.push_str(&format_message(referenced));
                }
                None => {
                    let _ = write!(
                        out,
                        "\n  Replying to message {parent} (not available, it may have been deleted)"
                    );
                }
            }
        }
        Ok(out)
    }

    #[tool(
        description = "Find replies to a message by scanning the messages posted after it (up to maxMessages, default 500, max 1000). Discord has no replies lookup, so replies outside the scanned window are not found"
    )]
    async fn get_message_replies(&self, Parameters(a): Parameters<RepliesArgs>) -> Result<String> {
        let channel = required(&a.channel_id, "channelId")?;
        let target = required(&a.message_id, "messageId")?;
        let max = scan_limit(a.max_messages)?;
        // Fails with a clear error if the message does not exist here.
        self.discord
            .get(&format!("/channels/{channel}/messages/{target}"))
            .await?;
        let mut replies: Vec<Value> = Vec::new();
        let mut scanned = 0i64;
        let mut newest = target.to_owned();
        let mut reached_latest = false;
        while scanned < max {
            let batch = history(
                &self.discord,
                channel,
                PAGE.min(max - scanned),
                &Cursor::After(&newest),
            )
            .await?;
            if batch.is_empty() {
                reached_latest = true;
                break;
            }
            scanned += i64::try_from(batch.len()).unwrap_or(PAGE);
            // `after` pages come newest first; continue from the newest ID.
            newest = batch
                .iter()
                .map(|m| s(m, "id"))
                .max_by_key(|id| id.parse::<u64>().unwrap_or(0))
                .unwrap_or(&newest)
                .to_owned();
            replies.extend(
                batch
                    .into_iter()
                    .filter(|m| replied_to_id(m) == Some(target)),
            );
        }
        if !reached_latest {
            reached_latest = history(&self.discord, channel, 1, &Cursor::After(&newest))
                .await?
                .is_empty();
        }
        replies.sort_by_key(|m| s(m, "id").parse::<u64>().unwrap_or(0));
        let coverage = if reached_latest {
            "up to the latest message"
        } else {
            "newer messages were not scanned"
        };
        if replies.is_empty() {
            return Ok(format!(
                "No replies to message {target} found (scanned {scanned} messages after it, {coverage})."
            ));
        }
        Ok(format!(
            "**Found {} replies to message {target} (scanned {scanned} messages after it, {coverage}):**\n{}",
            replies.len(),
            format_messages(&replies)
        ))
    }
}

/// Largest embed colour Discord accepts (24-bit RGB).
const MAX_COLOR: u32 = 0xFF_FFFF;

/// Parses an embed accent colour written as hex RGB, with or without a leading `#`.
fn embed_color(hex: &str) -> Result<u32> {
    u32::from_str_radix(hex.trim().trim_start_matches('#'), 16)
        .ok()
        .filter(|v| *v <= MAX_COLOR)
        .ok_or_else(|| invalid("color must be a hex RGB value such as 2B5DAE"))
}

fn reaction_parts(a: &ReactionArgs) -> Result<(&str, &str, String)> {
    let channel = required(&a.channel_id, "channelId")?;
    let message = required(&a.message_id, "messageId")?;
    let emoji = required(&a.emoji, "emoji")?;
    Ok((channel, message, encode(&reaction_emoji(emoji))))
}

#[cfg(test)]
mod embed_color_tests {
    use super::embed_color;

    #[test]
    fn parses_hex_with_or_without_hash() {
        assert_eq!(embed_color("003791").unwrap(), 0x00_3791);
        assert_eq!(embed_color(" #2B5DAE ").unwrap(), 0x2B_5DAE);
    }

    #[test]
    fn rejects_bad_or_too_large_values() {
        assert!(embed_color("zzz").is_err());
        assert!(embed_color("1000000").is_err());
        assert!(embed_color("").is_err());
    }
}
