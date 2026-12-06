//! Guild roles.

use rmcp::{handler::server::wrapper::Parameters, tool, tool_router};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;

use super::GuildArgs;
use super::channel::Body;
use crate::args::{given, required};
use crate::discord::{b, into_array, n, s};
use crate::error::{Result, invalid, not_found};
use crate::model::{permission_bits, permission_names};
use crate::server::DiscordMcp;

/// Largest RGB colour value.
const MAX_COLOR: i64 = 0x00FF_FFFF;

fn role_line(r: &Value) -> String {
    format!(
        "- **{}** (ID: {}) | Color: #{:06X} | Position: {} | Hoisted: {} | Mentionable: {} | Managed: {} | Permissions: {}",
        s(r, "name"),
        s(r, "id"),
        n(r, "color"),
        n(r, "position"),
        b(r, "hoist"),
        b(r, "mentionable"),
        b(r, "managed"),
        permission_names(permission_bits(r, "permissions")),
    )
}

fn color(value: Option<i64>) -> Result<Option<i64>> {
    match value {
        Some(c) if !(0..=MAX_COLOR).contains(&c) => {
            Err(invalid("color must be between 0 and 16777215 (0xFFFFFF)"))
        }
        other => Ok(other),
    }
}

fn permissions(value: Option<&String>) -> Result<Option<String>> {
    given(value)
        .map(|p| {
            p.parse::<u64>()
                .map(|bits| bits.to_string())
                .map_err(|_| invalid(format!("Invalid permissions bitfield: {p}")))
        })
        .transpose()
}

async fn find_role(mcp: &DiscordMcp, guild: &str, id: &str) -> Result<Value> {
    into_array(mcp.discord.get(&format!("/guilds/{guild}/roles")).await?)
        .into_iter()
        .find(|r| s(r, "id") == id)
        .ok_or_else(|| not_found("Role not found by roleId"))
}

/// Arguments for `create_role`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CreateRoleArgs {
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
    /// Name of the new role
    name: String,
    /// Color value as integer (e.g., 16711680 for red). Default is 0
    #[serde(default, deserialize_with = "crate::args::opt_i64")]
    color: Option<i64>,
    /// Whether the role should be displayed separately in the sidebar. Default is false
    #[serde(default, deserialize_with = "crate::args::opt_bool")]
    hoist: Option<bool>,
    /// Whether the role should be mentionable. Default is false
    #[serde(default, deserialize_with = "crate::args::opt_bool")]
    mentionable: Option<bool>,
    /// Permissions bitfield for the role as string. Default is 0
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    permissions: Option<String>,
}

/// Arguments for `edit_role`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct EditRoleArgs {
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
    /// ID of the role to edit
    #[serde(deserialize_with = "crate::args::string")]
    role_id: String,
    /// New name for the role
    #[serde(default)]
    name: Option<String>,
    /// New color value as integer
    #[serde(default, deserialize_with = "crate::args::opt_i64")]
    color: Option<i64>,
    /// New hoist setting
    #[serde(default, deserialize_with = "crate::args::opt_bool")]
    hoist: Option<bool>,
    /// New mentionable setting
    #[serde(default, deserialize_with = "crate::args::opt_bool")]
    mentionable: Option<bool>,
    /// New permissions bitfield as string
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    permissions: Option<String>,
}

/// Arguments for `delete_role`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DeleteRoleArgs {
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
    /// ID of the role to delete
    #[serde(deserialize_with = "crate::args::string")]
    role_id: String,
}

/// Arguments for `assign_role` / `remove_role`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MemberRoleArgs {
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
    /// ID of the user
    #[serde(deserialize_with = "crate::args::string")]
    user_id: String,
    /// ID of the role
    #[serde(deserialize_with = "crate::args::string")]
    role_id: String,
}

#[tool_router(router = role_router, vis = "pub(crate)")]
impl DiscordMcp {
    #[tool(
        description = "Returns a list of all roles on the server along with their ID, names, colors, positions, and permissions"
    )]
    async fn list_roles(&self, Parameters(a): Parameters<GuildArgs>) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let mut roles = into_array(self.discord.get(&format!("/guilds/{guild}/roles")).await?);
        roles.sort_by_key(|r| std::cmp::Reverse(n(r, "position")));
        Ok(format!(
            "**{} roles:**\n{}",
            roles.len(),
            roles.iter().map(role_line).collect::<Vec<_>>().join("\n")
        ))
    }

    #[tool(description = "Creates a new role on the server with specified parameters")]
    async fn create_role(&self, Parameters(a): Parameters<CreateRoleArgs>) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let body = Body::default()
            .set("name", required(&a.name, "name")?)
            .opt("color", color(a.color)?)
            .opt("hoist", a.hoist)
            .opt("mentionable", a.mentionable)
            .opt("permissions", permissions(a.permissions.as_ref())?)
            .value();
        let role = self
            .discord
            .post(&format!("/guilds/{guild}/roles"), &body, None)
            .await?;
        Ok(format!("Created role:\n{}", role_line(&role)))
    }

    #[tool(
        description = "Updates settings of an existing role. All parameters except guildId and roleId are optional"
    )]
    async fn edit_role(&self, Parameters(a): Parameters<EditRoleArgs>) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let id = required(&a.role_id, "roleId")?;
        let body = Body::default()
            .opt("name", given(a.name.as_ref()))
            .opt("color", color(a.color)?)
            .opt("hoist", a.hoist)
            .opt("mentionable", a.mentionable)
            .opt("permissions", permissions(a.permissions.as_ref())?)
            .non_empty("role setting")?;
        let role = self
            .discord
            .patch(&format!("/guilds/{guild}/roles/{id}"), &body, None)
            .await?;
        Ok(format!("Updated role:\n{}", role_line(&role)))
    }

    #[tool(description = "Permanently deletes a role from the server")]
    async fn delete_role(&self, Parameters(a): Parameters<DeleteRoleArgs>) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let id = required(&a.role_id, "roleId")?;
        let role = find_role(self, &guild, id).await?;
        if b(&role, "managed") {
            return Err(invalid(
                "This role is managed by an integration and cannot be deleted",
            ));
        }
        self.discord
            .delete(&format!("/guilds/{guild}/roles/{id}"), None)
            .await?;
        Ok(format!("Deleted role {} (ID: {id})", s(&role, "name")))
    }

    #[tool(description = "Assigns a specified role to a user")]
    async fn assign_role(&self, Parameters(a): Parameters<MemberRoleArgs>) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let user = required(&a.user_id, "userId")?;
        let id = required(&a.role_id, "roleId")?;
        let role = find_role(self, &guild, id).await?;
        self.discord
            .put(
                &format!("/guilds/{guild}/members/{user}/roles/{id}"),
                None,
                None,
            )
            .await?;
        Ok(format!("Assigned role {} to user {user}", s(&role, "name")))
    }

    #[tool(description = "Removes a specified role from a user")]
    async fn remove_role(&self, Parameters(a): Parameters<MemberRoleArgs>) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let user = required(&a.user_id, "userId")?;
        let id = required(&a.role_id, "roleId")?;
        let role = find_role(self, &guild, id).await?;
        self.discord
            .delete(&format!("/guilds/{guild}/members/{user}/roles/{id}"), None)
            .await?;
        Ok(format!(
            "Removed role {} from user {user}",
            s(&role, "name")
        ))
    }
}
