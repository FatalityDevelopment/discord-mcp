//! Discord constants and pure formatting helpers.
//!
//! Everything here is free of I/O so it can be unit-tested: channel types,
//! permission names, snowflake timestamps and the text formats the tools
//! return.

use serde_json::Value;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::discord::{n, s, str_field};
use crate::error::{Result, invalid};

/// Discord channel type numbers.
pub mod channel_type {
    /// Text channel in a guild.
    pub const TEXT: i64 = 0;
    /// Direct message.
    pub const DM: i64 = 1;
    /// Voice channel.
    pub const VOICE: i64 = 2;
    /// Category that groups channels.
    pub const CATEGORY: i64 = 4;
    /// Announcement (news) channel.
    pub const ANNOUNCEMENT: i64 = 5;
    /// Thread in an announcement channel.
    pub const ANNOUNCEMENT_THREAD: i64 = 10;
    /// Public thread.
    pub const PUBLIC_THREAD: i64 = 11;
    /// Private thread.
    pub const PRIVATE_THREAD: i64 = 12;
    /// Stage channel.
    pub const STAGE: i64 = 13;
    /// Forum channel.
    pub const FORUM: i64 = 15;
    /// Media channel.
    pub const MEDIA: i64 = 16;

    /// Human-readable name of a channel type.
    pub fn name(kind: i64) -> &'static str {
        match kind {
            TEXT => "text",
            DM => "dm",
            VOICE => "voice",
            3 => "group_dm",
            CATEGORY => "category",
            ANNOUNCEMENT => "announcement",
            ANNOUNCEMENT_THREAD => "announcement_thread",
            PUBLIC_THREAD => "public_thread",
            PRIVATE_THREAD => "private_thread",
            STAGE => "stage",
            14 => "directory",
            FORUM => "forum",
            MEDIA => "media",
            _ => "unknown",
        }
    }

    /// Whether the type is a thread.
    pub fn is_thread(kind: i64) -> bool {
        matches!(kind, ANNOUNCEMENT_THREAD | PUBLIC_THREAD | PRIVATE_THREAD)
    }
}

/// Discord permission bits with their API name and the JDA alias the upstream
/// Java server accepted, so both spellings keep working.
pub const PERMISSIONS: &[(u32, &str, &str)] = &[
    (0, "CREATE_INSTANT_INVITE", "CREATE_INSTANT_INVITE"),
    (1, "KICK_MEMBERS", "KICK_MEMBERS"),
    (2, "BAN_MEMBERS", "BAN_MEMBERS"),
    (3, "ADMINISTRATOR", "ADMINISTRATOR"),
    (4, "MANAGE_CHANNELS", "MANAGE_CHANNEL"),
    (5, "MANAGE_GUILD", "MANAGE_SERVER"),
    (6, "ADD_REACTIONS", "MESSAGE_ADD_REACTION"),
    (7, "VIEW_AUDIT_LOG", "VIEW_AUDIT_LOGS"),
    (8, "PRIORITY_SPEAKER", "PRIORITY_SPEAKER"),
    (9, "STREAM", "VOICE_STREAM"),
    (10, "VIEW_CHANNEL", "VIEW_CHANNEL"),
    (11, "SEND_MESSAGES", "MESSAGE_SEND"),
    (12, "SEND_TTS_MESSAGES", "MESSAGE_TTS"),
    (13, "MANAGE_MESSAGES", "MESSAGE_MANAGE"),
    (14, "EMBED_LINKS", "MESSAGE_EMBED_LINKS"),
    (15, "ATTACH_FILES", "MESSAGE_ATTACH_FILES"),
    (16, "READ_MESSAGE_HISTORY", "MESSAGE_HISTORY"),
    (17, "MENTION_EVERYONE", "MESSAGE_MENTION_EVERYONE"),
    (18, "USE_EXTERNAL_EMOJIS", "MESSAGE_EXT_EMOJI"),
    (19, "VIEW_GUILD_INSIGHTS", "VIEW_GUILD_INSIGHTS"),
    (20, "CONNECT", "VOICE_CONNECT"),
    (21, "SPEAK", "VOICE_SPEAK"),
    (22, "MUTE_MEMBERS", "VOICE_MUTE_OTHERS"),
    (23, "DEAFEN_MEMBERS", "VOICE_DEAF_OTHERS"),
    (24, "MOVE_MEMBERS", "VOICE_MOVE_OTHERS"),
    (25, "USE_VAD", "VOICE_USE_VAD"),
    (26, "CHANGE_NICKNAME", "NICKNAME_CHANGE"),
    (27, "MANAGE_NICKNAMES", "NICKNAME_MANAGE"),
    (28, "MANAGE_ROLES", "MANAGE_PERMISSIONS"),
    (29, "MANAGE_WEBHOOKS", "MANAGE_WEBHOOKS"),
    (30, "MANAGE_GUILD_EXPRESSIONS", "MANAGE_GUILD_EXPRESSIONS"),
    (31, "USE_APPLICATION_COMMANDS", "USE_APPLICATION_COMMANDS"),
    (32, "REQUEST_TO_SPEAK", "REQUEST_TO_SPEAK"),
    (33, "MANAGE_EVENTS", "MANAGE_EVENTS"),
    (34, "MANAGE_THREADS", "MANAGE_THREADS"),
    (35, "CREATE_PUBLIC_THREADS", "CREATE_PUBLIC_THREADS"),
    (36, "CREATE_PRIVATE_THREADS", "CREATE_PRIVATE_THREADS"),
    (37, "USE_EXTERNAL_STICKERS", "MESSAGE_EXT_STICKER"),
    (38, "SEND_MESSAGES_IN_THREADS", "MESSAGE_SEND_IN_THREADS"),
    (39, "USE_EMBEDDED_ACTIVITIES", "USE_EMBEDDED_ACTIVITIES"),
    (40, "MODERATE_MEMBERS", "MODERATE_MEMBERS"),
    (
        41,
        "VIEW_CREATOR_MONETIZATION_ANALYTICS",
        "VIEW_CREATOR_MONETIZATION_ANALYTICS",
    ),
    (42, "USE_SOUNDBOARD", "VOICE_USE_SOUNDBOARD"),
    (43, "CREATE_GUILD_EXPRESSIONS", "CREATE_GUILD_EXPRESSIONS"),
    (44, "CREATE_EVENTS", "CREATE_SCHEDULED_EVENTS"),
    (45, "USE_EXTERNAL_SOUNDS", "VOICE_USE_EXTERNAL_SOUNDS"),
    (46, "SEND_VOICE_MESSAGES", "MESSAGE_SEND_VOICE"),
    (48, "SET_VOICE_CHANNEL_STATUS", "VOICE_SET_STATUS"),
    (49, "SEND_POLLS", "MESSAGE_SEND_POLLS"),
    (50, "USE_EXTERNAL_APPS", "USE_EXTERNAL_APPLICATIONS"),
    (51, "PIN_MESSAGES", "PIN_MESSAGES"),
    (52, "BYPASS_SLOWMODE", "BYPASS_SLOWMODE"),
];

/// Parses a comma-separated list of permission names (API or JDA spelling,
/// case-insensitive) into a bitfield.
pub fn parse_permission_names(names: &str) -> Result<u64> {
    let mut bits = 0u64;
    for name in crate::args::csv(names) {
        let upper = name.to_ascii_uppercase();
        let (bit, _, _) = PERMISSIONS
            .iter()
            .find(|(_, api, jda)| *api == upper || *jda == upper)
            .ok_or_else(|| invalid(format!("Invalid permission name: {name}")))?;
        bits |= 1u64 << bit;
    }
    Ok(bits)
}

/// Parses either a raw bitfield or a list of names; giving both is an error.
pub fn parse_permissions(raw: Option<&str>, names: Option<&str>) -> Result<u64> {
    match (raw, names) {
        (Some(_), Some(_)) => Err(invalid(
            "Cannot specify both raw bitfield and permission names for the same field",
        )),
        (Some(raw), None) => raw
            .parse()
            .map_err(|_| invalid(format!("Invalid permission bitfield: {raw}"))),
        (None, Some(names)) => parse_permission_names(names),
        (None, None) => Ok(0),
    }
}

/// Lists the API names of the bits set in a permission bitfield.
pub fn permission_names(bits: u64) -> String {
    if bits == 0 {
        return "none".to_owned();
    }
    let names: Vec<&str> = PERMISSIONS
        .iter()
        .filter(|(bit, _, _)| bits & (1u64 << bit) != 0)
        .map(|(_, api, _)| *api)
        .collect();
    names.join(", ")
}

/// Reads a permission bitfield that Discord sends as a decimal string.
pub fn permission_bits(value: &Value, key: &str) -> u64 {
    s(value, key).parse().unwrap_or(0)
}

/// Milliseconds between the Unix epoch and the Discord epoch (2015-01-01).
const DISCORD_EPOCH_MS: i128 = 1_420_070_400_000;

/// Creation time encoded in a snowflake ID, as RFC 3339.
pub fn snowflake_time(id: &str) -> String {
    id.parse::<u64>()
        .ok()
        .and_then(|raw| {
            let ms = i128::from(raw >> 22) + DISCORD_EPOCH_MS;
            OffsetDateTime::from_unix_timestamp_nanos(ms * 1_000_000).ok()
        })
        .and_then(|t| t.format(&Rfc3339).ok())
        .unwrap_or_else(|| "unknown".to_owned())
}

/// Parses an ISO-8601 / RFC 3339 timestamp and returns it normalised.
pub fn parse_timestamp(value: &str, name: &str) -> Result<OffsetDateTime> {
    OffsetDateTime::parse(value.trim(), &Rfc3339).map_err(|_| {
        invalid(format!(
            "{name} must be an ISO-8601 timestamp such as 2026-01-31T18:00:00Z"
        ))
    })
}

/// Formats a timestamp as RFC 3339.
pub fn format_timestamp(t: OffsetDateTime) -> String {
    t.format(&Rfc3339).unwrap_or_else(|_| t.to_string())
}

/// Human-readable size, e.g. `1.5 KB`.
pub fn file_size(bytes: i64) -> String {
    #[allow(clippy::cast_precision_loss)] // display only
    let f = bytes as f64;
    match bytes {
        b if b < 1024 => format!("{b} B"),
        b if b < 1024 * 1024 => format!("{:.1} KB", f / 1024.0),
        b if b < 1024 * 1024 * 1024 => format!("{:.1} MB", f / (1024.0 * 1024.0)),
        _ => format!("{:.1} GB", f / (1024.0 * 1024.0 * 1024.0)),
    }
}

/// The name shown for a user: global display name, else username.
pub fn display_name(user: &Value) -> &str {
    str_field(user, "global_name")
        .filter(|g| !g.is_empty())
        .unwrap_or_else(|| s(user, "username"))
}

/// Message types that are real replies (`REPLY`).
const MESSAGE_TYPE_REPLY: i64 = 19;

/// ID of the message this one replies to, or `None` when it is not a reply.
/// Forwards, thread starters and crossposts also carry a reference but are
/// other message types, so they do not count.
pub fn replied_to_id(message: &Value) -> Option<&str> {
    if n(message, "type") != MESSAGE_TYPE_REPLY {
        return None;
    }
    message
        .get("message_reference")
        .and_then(|r| str_field(r, "message_id"))
}

/// One-line summary of an attachment.
pub fn attachment_summary(a: &Value) -> String {
    format!(
        "(Attachment ID: {}) `{}` ({}, {}) URL: {}",
        s(a, "id"),
        s(a, "filename"),
        file_size(n(a, "size")),
        str_field(a, "content_type").unwrap_or("unknown"),
        s(a, "url"),
    )
}

/// Formats one message the way `read_messages` lists it.
pub fn format_message(m: &Value) -> String {
    let author = m.get("author").unwrap_or(&Value::Null);
    let reply = replied_to_id(m)
        .map(|id| format!(" [Reply to: {id}]"))
        .unwrap_or_default();
    let mut out = format!(
        "- (ID: {}) **[{}]** (Author ID: {}) `{}`{}: ```{}```",
        s(m, "id"),
        s(author, "username"),
        s(author, "id"),
        s(m, "timestamp"),
        reply,
        s(m, "content"),
    );
    if let Some(attachments) = m.get("attachments").and_then(Value::as_array)
        && !attachments.is_empty()
    {
        out.push_str("\n  Attachments:");
        for a in attachments {
            out.push_str("\n    - ");
            out.push_str(&attachment_summary(a));
        }
    }
    out
}

/// Formats a list of messages, one per line.
pub fn format_messages(messages: &[Value]) -> String {
    messages
        .iter()
        .map(format_message)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Jump URL of a message (`@me` for DMs).
pub fn jump_url(guild_id: Option<&str>, channel_id: &str, message_id: &str) -> String {
    format!(
        "https://discord.com/channels/{}/{channel_id}/{message_id}",
        guild_id.unwrap_or("@me")
    )
}

/// Extracts the code from an invite code or URL (`https://discord.gg/abc`).
pub fn invite_code(input: &str) -> Result<String> {
    let trimmed = input.trim().trim_end_matches('/');
    let code = trimmed
        .rsplit('/')
        .next()
        .unwrap_or(trimmed)
        .split(['?', '#'])
        .next()
        .unwrap_or("");
    if code.is_empty() {
        Err(invalid("inviteCode cannot be empty"))
    } else {
        Ok(code.to_owned())
    }
}

/// Normalises an emoji for reaction endpoints: unicode as-is, custom emoji
/// `<:name:id>` / `<a:name:id>` / `:name:id` become `name:id`.
pub fn reaction_emoji(input: &str) -> String {
    let e = input.trim();
    let inner = e
        .strip_prefix('<')
        .and_then(|x| x.strip_suffix('>'))
        .unwrap_or(e);
    let inner = inner.strip_prefix("a:").unwrap_or(inner);
    let inner = inner.strip_prefix(':').unwrap_or(inner);
    match inner.rsplit_once(':') {
        Some((name, id)) if !name.is_empty() && id.chars().all(|c| c.is_ascii_digit()) => {
            format!("{name}:{id}")
        }
        _ => e.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn permissions_round_trip_both_spellings() {
        let bits = parse_permission_names("VIEW_CHANNEL, message_send,SEND_MESSAGES").unwrap();
        assert_eq!(bits, (1 << 10) | (1 << 11));
        assert_eq!(permission_names(bits), "VIEW_CHANNEL, SEND_MESSAGES");
        assert_eq!(permission_names(0), "none");
        assert!(parse_permission_names("NOPE").is_err());
        assert!(parse_permissions(Some("1"), Some("VIEW_CHANNEL")).is_err());
        assert_eq!(parse_permissions(Some("8"), None).unwrap(), 8);
    }

    #[test]
    fn snowflake_decodes_creation_time() {
        // Example from the Discord docs: 175928847299117063 -> 2016-04-30T11:18:25.796Z
        assert_eq!(
            snowflake_time("175928847299117063"),
            "2016-04-30T11:18:25.796Z"
        );
        assert_eq!(snowflake_time("x"), "unknown");
    }

    #[test]
    fn file_sizes() {
        assert_eq!(file_size(512), "512 B");
        assert_eq!(file_size(1536), "1.5 KB");
        assert_eq!(file_size(5 * 1024 * 1024), "5.0 MB");
    }

    #[test]
    fn replies_only_count_reply_type() {
        let reply = json!({"type": 19, "message_reference": {"message_id": "5"}});
        let forward = json!({"type": 0, "message_reference": {"message_id": "5"}});
        assert_eq!(replied_to_id(&reply), Some("5"));
        assert_eq!(replied_to_id(&forward), None);
    }

    #[test]
    fn message_format() {
        let m = json!({
            "id": "1", "type": 19, "content": "hi", "timestamp": "2026-01-01T00:00:00+00:00",
            "author": {"id": "2", "username": "bob"},
            "message_reference": {"message_id": "0"},
            "attachments": [{"id": "9", "filename": "a.png", "size": 2048, "url": "u"}]
        });
        assert_eq!(
            format_message(&m),
            "- (ID: 1) **[bob]** (Author ID: 2) `2026-01-01T00:00:00+00:00` [Reply to: 0]: ```hi```\n  Attachments:\n    - (Attachment ID: 9) `a.png` (2.0 KB, unknown) URL: u"
        );
    }

    #[test]
    fn invite_codes() {
        assert_eq!(invite_code("https://discord.gg/ABCde").unwrap(), "ABCde");
        assert_eq!(invite_code("discord.com/invite/xyz/").unwrap(), "xyz");
        assert_eq!(invite_code("abc").unwrap(), "abc");
        assert!(invite_code(" ").is_err());
    }

    #[test]
    fn reaction_emojis() {
        assert_eq!(reaction_emoji("👍"), "👍");
        assert_eq!(reaction_emoji("<:party:123>"), "party:123");
        assert_eq!(reaction_emoji("<a:spin:456>"), "spin:456");
        assert_eq!(reaction_emoji("party:123"), "party:123");
    }
}
