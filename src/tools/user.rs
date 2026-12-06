//! Guild members and direct (private) messages.

use rmcp::{handler::server::wrapper::Parameters, tool, tool_router};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use super::message::{Cursor, content_body, history, message_limit};
use crate::args::{in_range, required};
use crate::discord::{Discord, b, encode, into_array, s, str_field};
use crate::error::{Error, Result, invalid, not_found};
use crate::model::{format_messages, jump_url};
use crate::server::DiscordMcp;

/// Arguments for `get_user_id_by_name`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UserByNameArgs {
    /// Discord username (optionally username#discriminator)
    username: String,
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
}

/// Arguments for `get_member_by_id`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MemberByIdArgs {
    /// Discord user ID
    #[serde(deserialize_with = "crate::args::string")]
    user_id: String,
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
}

/// Arguments for `search_members`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SearchMembersArgs {
    /// Search query or Discord user ID
    #[serde(deserialize_with = "crate::args::string")]
    query: String,
    /// Maximum candidates to return (1-100, default 25)
    #[serde(default, deserialize_with = "crate::args::opt_i64")]
    count: Option<i64>,
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
}

/// Arguments for `send_private_message`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SendDmArgs {
    /// Discord user ID
    #[serde(deserialize_with = "crate::args::string")]
    user_id: String,
    /// Message content
    message: String,
}

/// Arguments for `edit_private_message`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct EditDmArgs {
    /// Discord user ID
    #[serde(deserialize_with = "crate::args::string")]
    user_id: String,
    /// Specific message ID
    #[serde(deserialize_with = "crate::args::string")]
    message_id: String,
    /// New message content
    new_message: String,
}

/// Arguments for `delete_private_message`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DeleteDmArgs {
    /// Discord user ID
    #[serde(deserialize_with = "crate::args::string")]
    user_id: String,
    /// Specific message ID
    #[serde(deserialize_with = "crate::args::string")]
    message_id: String,
}

/// Arguments for `read_private_messages`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReadDmArgs {
    /// Discord user ID
    #[serde(deserialize_with = "crate::args::string")]
    user_id: String,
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

/// Opens (or reuses) the DM channel with a user and returns its ID.
async fn dm_channel(discord: &Discord, user_id: &str) -> Result<String> {
    let channel = discord
        .post(
            "/users/@me/channels",
            &json!({ "recipient_id": user_id }),
            None,
        )
        .await
        .map_err(|e| match e {
            Error::Api {
                status: 400 | 404, ..
            } => not_found("User not found by userId"),
            other => other,
        })?;
    Ok(s(&channel, "id").to_owned())
}

/// Fetches a member, `None` when the user is not in the guild.
pub(super) async fn fetch_member(
    discord: &Discord,
    guild: &str,
    user: &str,
) -> Result<Option<Value>> {
    match discord
        .get(&format!("/guilds/{guild}/members/{user}"))
        .await
    {
        Ok(member) => Ok(Some(member)),
        Err(Error::Api { status: 404, .. }) => Ok(None),
        Err(e) => Err(e),
    }
}

fn none_if_blank(v: Option<&str>) -> &str {
    v.filter(|x| !x.trim().is_empty()).unwrap_or("none")
}

fn effective_name(member: &Value) -> &str {
    let user = member.get("user").unwrap_or(&Value::Null);
    str_field(member, "nick")
        .or_else(|| str_field(user, "global_name"))
        .unwrap_or_else(|| s(user, "username"))
}

fn member_summary(member: &Value) -> String {
    let user = member.get("user").unwrap_or(&Value::Null);
    format!(
        "- User ID: {} | Username: {} | Global: {} | Nickname: {} | Effective: {} | Bot: {}",
        s(user, "id"),
        s(user, "username"),
        none_if_blank(str_field(user, "global_name")),
        none_if_blank(str_field(member, "nick")),
        effective_name(member),
        b(user, "bot"),
    )
}

fn member_matches(member: &Value, needle: &str) -> bool {
    let user = member.get("user").unwrap_or(&Value::Null);
    [
        str_field(user, "username"),
        str_field(user, "global_name"),
        str_field(member, "nick"),
    ]
    .into_iter()
    .flatten()
    .any(|v| v.to_lowercase().contains(needle))
}

fn is_snowflake(value: &str) -> bool {
    (17..=20).contains(&value.len()) && value.chars().all(|c| c.is_ascii_digit())
}

#[tool_router(router = user_router, vis = "pub(crate)")]
impl DiscordMcp {
    #[tool(
        description = "Get a Discord user's ID by exact username in a guild for ping usage <@id>. To match by nickname or global name, use search_members."
    )]
    async fn get_user_id_by_name(
        &self,
        Parameters(a): Parameters<UserByNameArgs>,
    ) -> Result<String> {
        let username = required(&a.username, "username")?;
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let (name, discriminator) = match username.rsplit_once('#') {
            Some((n, d)) => (n, Some(d)),
            None => (username, None),
        };
        let found = into_array(
            self.discord
                .get(&format!(
                    "/guilds/{guild}/members/search?query={}&limit=1000",
                    encode(name)
                ))
                .await?,
        );
        let members: Vec<&Value> = found
            .iter()
            .filter(|m| {
                let user = m.get("user").unwrap_or(&Value::Null);
                s(user, "username").eq_ignore_ascii_case(name)
                    && discriminator.is_none_or(|d| s(user, "discriminator") == d)
            })
            .collect();
        match members.as_slice() {
            [] => Err(not_found(format!("No user found with username {username}"))),
            [one] => Ok(s(one.get("user").unwrap_or(&Value::Null), "id").to_owned()),
            many => {
                let list: Vec<String> = many
                    .iter()
                    .map(|m| {
                        let u = m.get("user").unwrap_or(&Value::Null);
                        format!(
                            "{}#{} (ID: {})",
                            s(u, "username"),
                            s(u, "discriminator"),
                            s(u, "id")
                        )
                    })
                    .collect();
                Err(invalid(format!(
                    "Multiple users found with username '{username}'. List: {}. Please specify the full username#discriminator.",
                    list.join(", ")
                )))
            }
        }
    }

    #[tool(
        description = "Get a Discord guild member by stable user ID, including username, global name, nickname, effective name, bot flag, join time, and roles."
    )]
    async fn get_member_by_id(&self, Parameters(a): Parameters<MemberByIdArgs>) -> Result<String> {
        let user = required(&a.user_id, "userId")?;
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let member = fetch_member(&self.discord, &guild, user)
            .await?
            .ok_or_else(|| not_found(format!("No guild member found with userId {user}")))?;
        let roles = into_array(self.discord.get(&format!("/guilds/{guild}/roles")).await?);
        let member_roles: Vec<String> = member
            .get("roles")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|id| {
                let name = roles
                    .iter()
                    .find(|r| s(r, "id") == id)
                    .map_or("unknown", |r| s(r, "name"));
                format!("{name} (ID: {id})")
            })
            .collect();
        let roles_text = if member_roles.is_empty() {
            "none".to_owned()
        } else {
            member_roles.join(", ")
        };
        Ok(format!(
            "**Member found:**\n{} | Joined: {} | Roles: {roles_text}",
            member_summary(&member),
            s(&member, "joined_at"),
        ))
    }

    #[tool(
        description = "Search Discord guild members by ID, username, global name, nickname, or effective name. Returns candidates with stable user IDs for reconciliation."
    )]
    async fn search_members(&self, Parameters(a): Parameters<SearchMembersArgs>) -> Result<String> {
        let query = required(&a.query, "query")?;
        let limit =
            usize::try_from(in_range(a.count, "count", 1, 100)?.unwrap_or(25)).unwrap_or(25);
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let mut candidates: Vec<Value> = Vec::new();
        let push = |m: Value, list: &mut Vec<Value>| {
            let id = m
                .get("user")
                .map(|u| s(u, "id").to_owned())
                .unwrap_or_default();
            if list.len() < limit
                && !list
                    .iter()
                    .any(|c| c.get("user").is_some_and(|u| s(u, "id") == id))
            {
                list.push(m);
            }
        };
        if is_snowflake(query)
            && let Some(member) = fetch_member(&self.discord, &guild, query).await?
        {
            push(member, &mut candidates);
        }
        // Discord's member search matches username and nickname prefixes.
        let prefix = into_array(
            self.discord
                .get(&format!(
                    "/guilds/{guild}/members/search?query={}&limit=1000",
                    encode(query)
                ))
                .await?,
        );
        for m in prefix {
            push(m, &mut candidates);
        }
        // Substring matches on global names and nicknames need the member list
        // (requires the Server Members privileged intent).
        if candidates.len() < limit {
            let needle = query.to_lowercase();
            if let Ok(all) = self
                .discord
                .get_all_after(&format!("/guilds/{guild}/members"), 1000, 10_000)
                .await
            {
                for m in all.into_iter().filter(|m| member_matches(m, &needle)) {
                    push(m, &mut candidates);
                }
            }
        }
        if candidates.is_empty() {
            return Ok(format!("No members found for query {query}"));
        }
        let lines: Vec<String> = candidates.iter().map(member_summary).collect();
        Ok(format!(
            "**Found {} member candidate(s):**\n{}",
            lines.len(),
            lines.join("\n")
        ))
    }

    #[tool(description = "Send a private message to a specific user")]
    async fn send_private_message(&self, Parameters(a): Parameters<SendDmArgs>) -> Result<String> {
        let user = required(&a.user_id, "userId")?;
        required(&a.message, "message")?;
        let channel = dm_channel(&self.discord, user).await?;
        let sent = self
            .discord
            .post(
                &format!("/channels/{channel}/messages"),
                &content_body(&a.message),
                None,
            )
            .await?;
        Ok(format!(
            "Message sent successfully. Message link: {}",
            jump_url(None, &channel, s(&sent, "id"))
        ))
    }

    #[tool(description = "Edit a private message from a specific user")]
    async fn edit_private_message(&self, Parameters(a): Parameters<EditDmArgs>) -> Result<String> {
        let user = required(&a.user_id, "userId")?;
        let message = required(&a.message_id, "messageId")?;
        required(&a.new_message, "newMessage")?;
        let channel = dm_channel(&self.discord, user).await?;
        self.discord
            .patch(
                &format!("/channels/{channel}/messages/{message}"),
                &content_body(&a.new_message),
                None,
            )
            .await?;
        Ok(format!(
            "Message edited successfully. Message link: {}",
            jump_url(None, &channel, message)
        ))
    }

    #[tool(description = "Delete a private message from a specific user")]
    async fn delete_private_message(
        &self,
        Parameters(a): Parameters<DeleteDmArgs>,
    ) -> Result<String> {
        let user = required(&a.user_id, "userId")?;
        let message = required(&a.message_id, "messageId")?;
        let channel = dm_channel(&self.discord, user).await?;
        self.discord
            .delete(&format!("/channels/{channel}/messages/{message}"), None)
            .await?;
        Ok("Message deleted successfully".to_owned())
    }

    #[tool(
        description = "Read private message history from a specific user, optionally paginated with before/after/around. Includes author IDs, reply markers and attachment metadata"
    )]
    async fn read_private_messages(&self, Parameters(a): Parameters<ReadDmArgs>) -> Result<String> {
        let user = required(&a.user_id, "userId")?;
        let limit = message_limit(a.count)?;
        let cursor = Cursor::from_args(a.before.as_ref(), a.after.as_ref(), a.around.as_ref())?;
        let channel = dm_channel(&self.discord, user).await?;
        let messages = history(&self.discord, &channel, limit, &cursor).await?;
        Ok(format!(
            "**Retrieved {} messages:** \n{}",
            messages.len(),
            format_messages(&messages)
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn member_formatting_and_matching() {
        let m = json!({"nick": "Bobby", "user": {"id": "1", "username": "bob", "global_name": "Robert", "bot": false}});
        assert_eq!(
            member_summary(&m),
            "- User ID: 1 | Username: bob | Global: Robert | Nickname: Bobby | Effective: Bobby | Bot: false"
        );
        assert!(member_matches(&m, "robe"));
        assert!(!member_matches(&m, "alice"));
        assert!(is_snowflake("175928847299117063"));
        assert!(!is_snowflake("bob"));
    }
}
