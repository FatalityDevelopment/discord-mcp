//! Forum channels and their posts.

use rmcp::{handler::server::wrapper::Parameters, tool, tool_router};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use super::GuildArgs;
use super::channel::{Body, ChannelArgs, MAX_SLOWMODE, guild_channel, guild_channels};
use super::thread::{active_threads, thread_line};
use crate::args::{csv, given, in_range, required};
use crate::discord::{b, n, s, str_field};
use crate::error::{Result, invalid};
use crate::model::channel_type;
use crate::server::DiscordMcp;

/// Thread flag marking a pinned forum post.
const FLAG_PINNED: i64 = 1 << 1;

fn sort_order(value: &str) -> Result<i64> {
    match value.trim().to_ascii_uppercase().as_str() {
        "RECENT_ACTIVITY" | "LATEST_ACTIVITY" => Ok(0),
        "CREATION_TIME" | "CREATION_DATE" => Ok(1),
        _ => Err(invalid(
            "defaultSort must be RECENT_ACTIVITY or CREATION_TIME",
        )),
    }
}

fn sort_name(value: Option<i64>) -> &'static str {
    match value {
        Some(0) => "RECENT_ACTIVITY",
        Some(1) => "CREATION_TIME",
        _ => "default",
    }
}

fn layout(value: &str) -> Result<i64> {
    match value.trim().to_ascii_uppercase().as_str() {
        "LIST_VIEW" | "LIST" => Ok(1),
        "GALLERY_VIEW" | "GALLERY" => Ok(2),
        _ => Err(invalid("defaultLayout must be LIST_VIEW or GALLERY_VIEW")),
    }
}

fn layout_name(value: i64) -> &'static str {
    match value {
        1 => "LIST_VIEW",
        2 => "GALLERY_VIEW",
        _ => "default",
    }
}

fn tags(forum: &Value) -> Vec<Value> {
    forum
        .get("available_tags")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn tag_line(t: &Value) -> String {
    let emoji = str_field(t, "emoji_name")
        .map(str::to_owned)
        .or_else(|| str_field(t, "emoji_id").map(|id| format!("custom emoji {id}")))
        .unwrap_or_else(|| "none".to_owned());
    format!(
        "- **{}** (ID: {}) | Moderated: {} | Emoji: {emoji}",
        s(t, "name"),
        s(t, "id"),
        b(t, "moderated")
    )
}

fn is_forum(kind: i64) -> bool {
    kind == channel_type::FORUM || kind == channel_type::MEDIA
}

impl DiscordMcp {
    async fn forum(&self, guild_id: Option<&String>, channel: &str) -> Result<(String, Value)> {
        let guild = self.discord.guild_id(guild_id)?;
        let id = required(channel, "channelId")?;
        let c = guild_channel(&self.discord, &guild, id).await?;
        if is_forum(n(&c, "type")) {
            Ok((guild, c))
        } else {
            Err(invalid(format!(
                "Channel {id} is a {} channel, not a forum channel",
                channel_type::name(n(&c, "type"))
            )))
        }
    }
}

/// Arguments for `create_forum_channel`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CreateForumArgs {
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
    /// Channel name
    name: String,
    /// Category ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    category_id: Option<String>,
    /// Default post guidelines / topic
    #[serde(default)]
    topic: Option<String>,
    /// Whether channel is NSFW
    #[serde(default, deserialize_with = "crate::args::opt_bool")]
    nsfw: Option<bool>,
    /// Default slowmode for new posts in seconds (0-21600)
    #[serde(default, deserialize_with = "crate::args::opt_i64")]
    slowmode: Option<i64>,
    /// Position in channel list
    #[serde(default, deserialize_with = "crate::args::opt_i64")]
    position: Option<i64>,
}

/// Arguments for `edit_forum_channel`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct EditForumArgs {
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
    /// Forum channel ID
    #[serde(deserialize_with = "crate::args::string")]
    channel_id: String,
    /// New channel name
    #[serde(default)]
    name: Option<String>,
    /// New channel topic / post guidelines
    #[serde(default)]
    topic: Option<String>,
    /// Whether channel is NSFW
    #[serde(default, deserialize_with = "crate::args::opt_bool")]
    nsfw: Option<bool>,
    /// Default slowmode for new posts in seconds (0-21600)
    #[serde(default, deserialize_with = "crate::args::opt_i64")]
    slowmode: Option<i64>,
    /// Category ID (empty to remove from category)
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    category_id: Option<String>,
    /// Position in channel list
    #[serde(default, deserialize_with = "crate::args::opt_i64")]
    position: Option<i64>,
    /// Default sort order: RECENT_ACTIVITY or CREATION_TIME
    #[serde(default)]
    default_sort: Option<String>,
    /// Default layout: LIST_VIEW or GALLERY_VIEW
    #[serde(default)]
    default_layout: Option<String>,
    /// Replace the forum's tags: JSON array of {"name", optional "emoji", optional
    /// "moderated"}, e.g. [{"name":"PS2","emoji":"🎮"}]. Tags matching an existing
    /// name keep their ID; tags left out are removed. Up to 20, names up to 20 characters.
    #[serde(default)]
    tags: Option<String>,
    /// Default reaction emoji for new posts (unicode or <:name:id>); empty string removes it
    #[serde(default)]
    default_reaction: Option<String>,
    /// Reason for audit log
    #[serde(default)]
    reason: Option<String>,
}

/// Arguments for `create_forum_post`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CreatePostArgs {
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
    /// Forum channel ID
    #[serde(deserialize_with = "crate::args::string")]
    channel_id: String,
    /// Post title
    title: String,
    /// Content of the initial message
    message: String,
    /// Comma-separated tag IDs to apply
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    tag_ids: Option<String>,
    /// Optional comma-separated local files to attach to the first message (up to
    /// 10). Uploads must be enabled with DISCORD_UPLOAD_DIR; relative paths resolve inside it.
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    files: Option<String>,
}

/// One forum tag, as given to `edit_forum_channel`'s `tags`.
#[derive(Debug, Deserialize)]
struct TagSpec {
    name: String,
    #[serde(default)]
    emoji: Option<String>,
    #[serde(default)]
    moderated: bool,
}

/// Most tags a forum can have, and the longest tag name.
const MAX_TAGS: usize = 20;
const MAX_TAG_NAME: usize = 20;
/// Discord's limit on a thread (forum post) name.
const MAX_POST_TITLE: usize = 100;

/// Emoji fields for a tag or default reaction: a custom emoji (`<:name:id>`,
/// `name:id`) by ID, anything else as a unicode emoji.
fn emoji_fields(emoji: Option<&str>) -> Value {
    match emoji.map(str::trim).filter(|e| !e.is_empty()) {
        None => json!({ "emoji_id": null, "emoji_name": null }),
        Some(e) => match crate::model::reaction_emoji(e).rsplit_once(':') {
            Some((_, id)) if id.chars().all(|c| c.is_ascii_digit()) => {
                json!({ "emoji_id": id, "emoji_name": null })
            }
            _ => json!({ "emoji_id": null, "emoji_name": e }),
        },
    }
}

/// Builds `available_tags` from a JSON list of tags. A tag whose name matches
/// one the forum already has (ignoring case) keeps that tag's ID, so posts
/// keep it.
fn tag_list(spec: &str, current: &[Value]) -> Result<Value> {
    let specs: Vec<TagSpec> = serde_json::from_str(spec).map_err(|e| {
        invalid(format!(
            "tags must be a JSON array like [{{\"name\":\"PS2\",\"emoji\":\"🎮\"}}]: {e}"
        ))
    })?;
    if specs.len() > MAX_TAGS {
        return Err(invalid(format!("A forum can have at most {MAX_TAGS} tags")));
    }
    let mut out = Vec::with_capacity(specs.len());
    for t in &specs {
        let name = t.name.trim();
        if name.is_empty() || name.chars().count() > MAX_TAG_NAME {
            return Err(invalid(format!(
                "Tag name {name:?} must be 1-{MAX_TAG_NAME} characters"
            )));
        }
        let mut tag = emoji_fields(t.emoji.as_deref());
        tag["name"] = json!(name);
        tag["moderated"] = json!(t.moderated);
        if let Some(old) = current
            .iter()
            .find(|c| s(c, "name").eq_ignore_ascii_case(name))
        {
            tag["id"] = json!(s(old, "id"));
        }
        out.push(tag);
    }
    Ok(Value::Array(out))
}

/// Arguments for `modify_forum_post`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ModifyPostArgs {
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
    /// Forum post (thread) ID
    #[serde(deserialize_with = "crate::args::string")]
    post_id: String,
    /// New post title (1-100 characters)
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    name: Option<String>,
    /// Lock state (true/false)
    #[serde(default, deserialize_with = "crate::args::opt_bool")]
    locked: Option<bool>,
    /// Archive state (true/false)
    #[serde(default, deserialize_with = "crate::args::opt_bool")]
    archived: Option<bool>,
    /// Pin state (true/false)
    #[serde(default, deserialize_with = "crate::args::opt_bool")]
    pinned: Option<bool>,
    /// Comma-separated tag IDs to set (empty string to clear)
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    tag_ids: Option<String>,
    /// Reason for audit log
    #[serde(default)]
    reason: Option<String>,
}

#[tool_router(router = forum_router, vis = "pub(crate)")]
impl DiscordMcp {
    #[tool(description = "Create a new forum channel")]
    async fn create_forum_channel(
        &self,
        Parameters(a): Parameters<CreateForumArgs>,
    ) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let body = Body::default()
            .set("name", required(&a.name, "name")?)
            .set("type", channel_type::FORUM)
            .opt("parent_id", given(a.category_id.as_ref()))
            .opt("topic", given(a.topic.as_ref()))
            .opt("nsfw", a.nsfw)
            .opt(
                "default_thread_rate_limit_per_user",
                in_range(a.slowmode, "slowmode", 0, MAX_SLOWMODE)?,
            )
            .opt("position", a.position)
            .value();
        let c = self
            .discord
            .post(&format!("/guilds/{guild}/channels"), &body, None)
            .await?;
        Ok(format!(
            "Created forum channel: {} (ID: {})",
            s(&c, "name"),
            s(&c, "id")
        ))
    }

    #[tool(
        description = "Edit settings of a forum channel (name, topic, nsfw, slowmode, category, position, default sort, default layout, tags, default reaction)"
    )]
    async fn edit_forum_channel(&self, Parameters(a): Parameters<EditForumArgs>) -> Result<String> {
        let (_, c) = self.forum(a.guild_id.as_ref(), &a.channel_id).await?;
        let available_tags = given(a.tags.as_ref())
            .map(|spec| tag_list(spec, &tags(&c)))
            .transpose()?;
        let default_reaction = a.default_reaction.as_deref().map(|e| {
            if e.trim().is_empty() {
                Value::Null
            } else {
                emoji_fields(Some(e))
            }
        });
        let body = Body::default()
            .opt("available_tags", available_tags)
            .opt("default_reaction_emoji", default_reaction)
            .opt("name", given(a.name.as_ref()))
            .opt("topic", a.topic.as_deref())
            .opt("nsfw", a.nsfw)
            .opt(
                "default_thread_rate_limit_per_user",
                in_range(a.slowmode, "slowmode", 0, MAX_SLOWMODE)?,
            )
            .parent(a.category_id.as_ref())
            .opt("position", a.position)
            .opt(
                "default_sort_order",
                given(a.default_sort.as_ref()).map(sort_order).transpose()?,
            )
            .opt(
                "default_forum_layout",
                given(a.default_layout.as_ref()).map(layout).transpose()?,
            )
            .non_empty("setting")?;
        let edited = self
            .discord
            .patch(
                &format!("/channels/{}", s(&c, "id")),
                &body,
                a.reason.as_deref(),
            )
            .await?;
        Ok(format!(
            "Edited forum channel: {} (ID: {})",
            s(&edited, "name"),
            s(&edited, "id")
        ))
    }

    #[tool(description = "List all forum channels in the server")]
    async fn list_forum_channels(&self, Parameters(a): Parameters<GuildArgs>) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let forums: Vec<String> = guild_channels(&self.discord, &guild)
            .await?
            .iter()
            .filter(|c| is_forum(n(c, "type")))
            .map(|c| {
                format!(
                    "- **{}** (ID: {}) | Type: {} | Tags: {} | Category ID: {}",
                    s(c, "name"),
                    s(c, "id"),
                    channel_type::name(n(c, "type")),
                    tags(c).len(),
                    str_field(c, "parent_id").unwrap_or("none")
                )
            })
            .collect();
        if forums.is_empty() {
            return Ok("No forum channels found".to_owned());
        }
        Ok(format!(
            "**{} forum channels:**\n{}",
            forums.len(),
            forums.join("\n")
        ))
    }

    #[tool(
        description = "Get detailed information about a forum channel including tags and settings"
    )]
    async fn get_forum_channel_info(
        &self,
        Parameters(a): Parameters<ChannelArgs>,
    ) -> Result<String> {
        let (_, c) = self.forum(a.guild_id.as_ref(), &a.channel_id).await?;
        let tag_list = tags(&c);
        let default_reaction = c
            .get("default_reaction_emoji")
            .filter(|e| !e.is_null())
            .and_then(|e| str_field(e, "emoji_name").or_else(|| str_field(e, "emoji_id")))
            .unwrap_or("none");
        let mut out = format!(
            "**Forum channel info:**\n- Name: {}\n- ID: {}\n- Topic / guidelines: {}\n- NSFW: {}\n- Default post slowmode: {}s\n\
             - Default sort: {}\n- Default layout: {}\n- Default reaction: {default_reaction}\n- Category ID: {}\n- Position: {}\n- Tags ({}):",
            s(&c, "name"),
            s(&c, "id"),
            str_field(&c, "topic").unwrap_or("none"),
            b(&c, "nsfw"),
            n(&c, "default_thread_rate_limit_per_user"),
            sort_name(c.get("default_sort_order").and_then(Value::as_i64)),
            layout_name(n(&c, "default_forum_layout")),
            str_field(&c, "parent_id").unwrap_or("none"),
            n(&c, "position"),
            tag_list.len(),
        );
        for t in &tag_list {
            out.push_str("\n  ");
            out.push_str(&tag_line(t));
        }
        Ok(out)
    }

    #[tool(description = "List all available tags in a forum channel")]
    async fn list_forum_tags(&self, Parameters(a): Parameters<ChannelArgs>) -> Result<String> {
        let (_, c) = self.forum(a.guild_id.as_ref(), &a.channel_id).await?;
        let tag_list = tags(&c);
        if tag_list.is_empty() {
            return Ok(format!("Forum {} has no tags", s(&c, "name")));
        }
        Ok(format!(
            "**{} tags in forum {}:**\n{}",
            tag_list.len(),
            s(&c, "name"),
            tag_list.iter().map(tag_line).collect::<Vec<_>>().join("\n")
        ))
    }

    #[tool(
        description = "Create a new forum post (thread) with an initial message in a forum channel, optionally with local files attached (needs DISCORD_UPLOAD_DIR)"
    )]
    async fn create_forum_post(&self, Parameters(a): Parameters<CreatePostArgs>) -> Result<String> {
        let (_, c) = self.forum(a.guild_id.as_ref(), &a.channel_id).await?;
        let title = required(&a.title, "title")?;
        required(&a.message, "message")?;
        let applied: Vec<String> = given(a.tag_ids.as_ref()).map(csv).unwrap_or_default();
        let known = tags(&c);
        if let Some(bad) = applied
            .iter()
            .find(|id| !known.iter().any(|t| s(t, "id") == id.as_str()))
        {
            return Err(invalid(format!("Tag {bad} does not exist in this forum")));
        }
        let path = format!("/channels/{}/threads", s(&c, "id"));
        let body =
            json!({ "name": title, "message": { "content": a.message }, "applied_tags": applied });
        let post = match given(a.files.as_ref()) {
            Some(files) => {
                let files = self.discord.read_uploads(files).await?;
                self.discord.post_files(&path, &body, &files, None).await?
            }
            None => self.discord.post(&path, &body, None).await?,
        };
        Ok(format!(
            "Created forum post **{}** (ID: {}) in forum {}. Use the post ID as channelId to read or send messages.",
            s(&post, "name"),
            s(&post, "id"),
            s(&c, "name")
        ))
    }

    #[tool(description = "List active posts (threads) in a forum channel")]
    async fn list_forum_posts(&self, Parameters(a): Parameters<ChannelArgs>) -> Result<String> {
        let (guild, c) = self.forum(a.guild_id.as_ref(), &a.channel_id).await?;
        let id = s(&c, "id");
        let posts: Vec<Value> = active_threads(&self.discord, &guild)
            .await?
            .into_iter()
            .filter(|t| s(t, "parent_id") == id)
            .collect();
        if posts.is_empty() {
            return Ok(format!("Forum {} has no active posts", s(&c, "name")));
        }
        Ok(format!(
            "**{} active posts in forum {}:**\n{}",
            posts.len(),
            s(&c, "name"),
            posts.iter().map(thread_line).collect::<Vec<_>>().join("\n")
        ))
    }

    #[tool(
        description = "Modify a forum post: rename it, lock/unlock, archive/unarchive, pin/unpin, or change applied tags"
    )]
    async fn modify_forum_post(&self, Parameters(a): Parameters<ModifyPostArgs>) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let id = required(&a.post_id, "postId")?;
        let name = a.name.as_deref().map(str::trim);
        if name.is_some_and(|n| n.is_empty() || n.chars().count() > MAX_POST_TITLE) {
            return Err(invalid(format!(
                "name must be 1-{MAX_POST_TITLE} characters"
            )));
        }
        let post = guild_channel(&self.discord, &guild, id).await?;
        if !channel_type::is_thread(n(&post, "type")) {
            return Err(invalid(format!("{id} is not a forum post")));
        }
        let mut body = Body::default()
            .opt("name", name)
            .opt("locked", a.locked)
            .opt("archived", a.archived);
        if let Some(pin) = a.pinned {
            let flags = n(&post, "flags");
            body = body.set(
                "flags",
                if pin {
                    flags | FLAG_PINNED
                } else {
                    flags & !FLAG_PINNED
                },
            );
        }
        if let Some(tag_ids) = &a.tag_ids {
            body = body.set("applied_tags", csv(tag_ids));
        }
        let updated = self
            .discord
            .patch(
                &format!("/channels/{id}"),
                &body.non_empty("of name, locked, archived, pinned or tagIds")?,
                a.reason.as_deref(),
            )
            .await?;
        Ok(format!("Updated forum post:\n{}", thread_line(&updated)))
    }
}

#[cfg(test)]
mod tag_tests {
    // Test helpers: a failed unwrap is a failed test.
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn tags_keep_existing_ids_and_parse_emoji() {
        let current = vec![json!({ "id": "9", "name": "PS2" })];
        let list = tag_list(
            r#"[{"name":"ps2","emoji":"🎮"},{"name":"NDS","emoji":"<:ds:123>","moderated":true},{"name":"Guide"}]"#,
            &current,
        )
        .unwrap();
        assert_eq!(list[0]["id"], "9");
        assert_eq!(list[0]["emoji_name"], "🎮");
        assert!(list[1].get("id").is_none());
        assert_eq!(list[1]["emoji_id"], "123");
        assert_eq!(list[1]["moderated"], true);
        assert!(list[2]["emoji_name"].is_null());
    }

    #[test]
    fn bad_tag_lists_are_refused() {
        assert!(tag_list("not json", &[]).is_err());
        assert!(tag_list(r#"[{"name":""}]"#, &[]).is_err());
        assert!(tag_list(r#"[{"name":"a name that is far too long"}]"#, &[]).is_err());
        let many: Vec<String> = (0..21).map(|i| format!(r#"{{"name":"t{i}"}}"#)).collect();
        assert!(tag_list(&format!("[{}]", many.join(",")), &[]).is_err());
    }
}
