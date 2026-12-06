//! Guild scheduled events.

use rmcp::{handler::server::wrapper::Parameters, tool, tool_router};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use std::fmt::Write as _;

use super::channel::Body;
use crate::args::{given, in_range, required};
use crate::discord::{b, into_array, n, s, str_field};
use crate::error::{Result, invalid};
use crate::model::{format_timestamp, parse_timestamp};
use crate::server::DiscordMcp;

/// Scheduled event entity types.
mod entity {
    /// Event in a stage channel.
    pub const STAGE: i64 = 1;
    /// Event in a voice channel.
    pub const VOICE: i64 = 2;
    /// Event somewhere else (a location or link).
    pub const EXTERNAL: i64 = 3;
}

/// The only privacy level Discord supports (guild members only).
const PRIVACY_GUILD_ONLY: i64 = 2;

fn entity_name(kind: i64) -> &'static str {
    match kind {
        entity::STAGE => "Stage Instance",
        entity::VOICE => "Voice",
        entity::EXTERNAL => "External",
        _ => "Unknown",
    }
}

fn status_name(status: i64) -> &'static str {
    match status {
        1 => "Scheduled",
        2 => "Active",
        3 => "Completed",
        4 => "Canceled",
        _ => "Unknown",
    }
}

fn event_line(e: &Value) -> String {
    let location = e
        .get("entity_metadata")
        .and_then(|m| str_field(m, "location"))
        .or_else(|| str_field(e, "channel_id"))
        .unwrap_or("none");
    let mut line = format!(
        "- **{}** (ID: {}) | Type: {} | Status: {} | Start: {} | End: {} | Where: {location}",
        s(e, "name"),
        s(e, "id"),
        entity_name(n(e, "entity_type")),
        status_name(n(e, "status")),
        s(e, "scheduled_start_time"),
        str_field(e, "scheduled_end_time").unwrap_or("none"),
    );
    if e.get("user_count").is_some() {
        let _ = write!(line, " | Interested: {}", n(e, "user_count"));
    }
    if let Some(d) = str_field(e, "description").filter(|d| !d.is_empty()) {
        let _ = write!(line, "\n  Description: {d}");
    }
    line
}

fn timestamp(value: Option<&String>, name: &str) -> Result<Option<String>> {
    given(value)
        .map(|v| parse_timestamp(v, name).map(format_timestamp))
        .transpose()
}

/// Arguments for `create_guild_scheduled_event`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CreateEventArgs {
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
    /// Name of the event
    name: String,
    /// Description of the event
    #[serde(default)]
    description: Option<String>,
    /// ISO8601 timestamp for when the event starts
    scheduled_start_time: String,
    /// ISO8601 timestamp for when the event ends (Required for External events)
    #[serde(default)]
    scheduled_end_time: Option<String>,
    /// Type of event: 1=Stage Instance, 2=Voice, 3=External
    #[serde(default, deserialize_with = "crate::args::opt_i64")]
    entity_type: Option<i64>,
    /// Channel ID (Required for types 1 and 2)
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    channel_id: Option<String>,
    /// Location or link (Required for type 3 - External)
    #[serde(default)]
    location: Option<String>,
}

/// Arguments for `edit_guild_scheduled_event`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct EditEventArgs {
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
    /// ID of the scheduled event
    #[serde(deserialize_with = "crate::args::string")]
    event_id: String,
    /// New status: 1=Scheduled, 2=Active (start), 3=Completed, 4=Canceled
    #[serde(default, deserialize_with = "crate::args::opt_i64")]
    status: Option<i64>,
    /// New name
    #[serde(default)]
    name: Option<String>,
    /// New description
    #[serde(default)]
    description: Option<String>,
    /// New ISO8601 start time
    #[serde(default)]
    scheduled_start_time: Option<String>,
    /// New location (for External events)
    #[serde(default)]
    location: Option<String>,
}

/// Arguments: guild and event.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct EventArgs {
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
    /// ID of the scheduled event
    #[serde(deserialize_with = "crate::args::string")]
    event_id: String,
}

/// Arguments for `list_guild_scheduled_events`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ListEventsArgs {
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
    /// Whether to include interested user count (default true)
    #[serde(default, deserialize_with = "crate::args::opt_bool")]
    with_user_count: Option<bool>,
}

/// Arguments for `get_guild_scheduled_event_users`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct EventUsersArgs {
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
    /// ID of the scheduled event
    #[serde(deserialize_with = "crate::args::string")]
    event_id: String,
    /// Max number of users to return (1-100, default 100)
    #[serde(default, deserialize_with = "crate::args::opt_i64")]
    limit: Option<i64>,
    /// Whether to include full member data with roles (default true)
    #[serde(default, deserialize_with = "crate::args::opt_bool")]
    with_member: Option<bool>,
}

#[tool_router(router = event_router, vis = "pub(crate)")]
impl DiscordMcp {
    #[tool(description = "Schedule a new event on the server (voice, stage, or external)")]
    async fn create_guild_scheduled_event(
        &self,
        Parameters(a): Parameters<CreateEventArgs>,
    ) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let name = required(&a.name, "name")?;
        let start = timestamp(Some(&a.scheduled_start_time), "scheduledStartTime")?
            .ok_or_else(|| invalid("scheduledStartTime cannot be empty"))?;
        let end = timestamp(a.scheduled_end_time.as_ref(), "scheduledEndTime")?;
        let kind = a
            .entity_type
            .ok_or_else(|| invalid("entityType is required (1, 2 or 3)"))?;
        let mut body = Body::default()
            .set("name", name)
            .set("privacy_level", PRIVACY_GUILD_ONLY)
            .set("scheduled_start_time", start)
            .set("entity_type", kind)
            .opt("description", given(a.description.as_ref()))
            .opt("scheduled_end_time", end.clone());
        match kind {
            entity::STAGE | entity::VOICE => {
                let channel = given(a.channel_id.as_ref())
                    .ok_or_else(|| invalid("channelId is required for stage and voice events"))?;
                body = body.set("channel_id", channel);
            }
            entity::EXTERNAL => {
                let location = given(a.location.as_ref())
                    .ok_or_else(|| invalid("location is required for external events"))?;
                if end.is_none() {
                    return Err(invalid("scheduledEndTime is required for external events"));
                }
                body = body.set("entity_metadata", json!({ "location": location }));
            }
            _ => {
                return Err(invalid(
                    "entityType must be 1 (Stage), 2 (Voice) or 3 (External)",
                ));
            }
        }
        let event = self
            .discord
            .post(
                &format!("/guilds/{guild}/scheduled-events"),
                &body.value(),
                None,
            )
            .await?;
        Ok(format!("Created scheduled event:\n{}", event_line(&event)))
    }

    #[tool(
        description = "Modify details of an existing event or change its status (start, complete, cancel)"
    )]
    async fn edit_guild_scheduled_event(
        &self,
        Parameters(a): Parameters<EditEventArgs>,
    ) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let id = required(&a.event_id, "eventId")?;
        let body = Body::default()
            .opt("status", in_range(a.status, "status", 1, 4)?)
            .opt("name", given(a.name.as_ref()))
            .opt("description", a.description.as_deref())
            .opt(
                "scheduled_start_time",
                timestamp(a.scheduled_start_time.as_ref(), "scheduledStartTime")?,
            )
            .opt(
                "entity_metadata",
                given(a.location.as_ref()).map(|l| json!({ "location": l })),
            )
            .non_empty("event field")?;
        let event = self
            .discord
            .patch(
                &format!("/guilds/{guild}/scheduled-events/{id}"),
                &body,
                None,
            )
            .await?;
        Ok(format!("Updated scheduled event:\n{}", event_line(&event)))
    }

    #[tool(description = "Permanently delete a scheduled event")]
    async fn delete_guild_scheduled_event(
        &self,
        Parameters(a): Parameters<EventArgs>,
    ) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let id = required(&a.event_id, "eventId")?;
        let event = self
            .discord
            .get(&format!("/guilds/{guild}/scheduled-events/{id}"))
            .await?;
        self.discord
            .delete(&format!("/guilds/{guild}/scheduled-events/{id}"), None)
            .await?;
        Ok(format!(
            "Deleted scheduled event {} (ID: {id})",
            s(&event, "name")
        ))
    }

    #[tool(description = "List all active and scheduled events on the server")]
    async fn list_guild_scheduled_events(
        &self,
        Parameters(a): Parameters<ListEventsArgs>,
    ) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let with_count = a.with_user_count.unwrap_or(true);
        let events = into_array(
            self.discord
                .get(&format!(
                    "/guilds/{guild}/scheduled-events?with_user_count={with_count}"
                ))
                .await?,
        );
        if events.is_empty() {
            return Ok("No scheduled events".to_owned());
        }
        Ok(format!(
            "**{} scheduled events:**\n{}",
            events.len(),
            events.iter().map(event_line).collect::<Vec<_>>().join("\n")
        ))
    }

    #[tool(description = "Get list of users interested in a scheduled event")]
    async fn get_guild_scheduled_event_users(
        &self,
        Parameters(a): Parameters<EventUsersArgs>,
    ) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let id = required(&a.event_id, "eventId")?;
        let limit = in_range(a.limit, "limit", 1, 100)?.unwrap_or(100);
        let with_member = a.with_member.unwrap_or(true);
        let users = into_array(
            self.discord
                .get(&format!(
                    "/guilds/{guild}/scheduled-events/{id}/users?limit={limit}&with_member={with_member}"
                ))
                .await?,
        );
        if users.is_empty() {
            return Ok("No interested users".to_owned());
        }
        let lines: Vec<String> = users
            .iter()
            .map(|entry| {
                let u = entry.get("user").unwrap_or(&Value::Null);
                let mut line = format!(
                    "- {} (ID: {}) | Bot: {}",
                    s(u, "username"),
                    s(u, "id"),
                    b(u, "bot")
                );
                if let Some(m) = entry.get("member") {
                    let roles: Vec<&str> = m
                        .get("roles")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .collect();
                    let _ = write!(
                        line,
                        " | Nickname: {} | Role IDs: {}",
                        str_field(m, "nick").unwrap_or("none"),
                        if roles.is_empty() {
                            "none".to_owned()
                        } else {
                            roles.join(", ")
                        }
                    );
                }
                line
            })
            .collect();
        Ok(format!(
            "**{} interested users:**\n{}",
            users.len(),
            lines.join("\n")
        ))
    }
}
