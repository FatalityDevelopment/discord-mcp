//! Channel categories.

use rmcp::{handler::server::wrapper::Parameters, tool, tool_router};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;

use super::channel::{Body, category_body, channel_line, guild_channel, guild_channels};
use crate::args::{given, required};
use crate::discord::{n, s};
use crate::error::{Result, invalid, not_found};
use crate::model::channel_type;
use crate::server::DiscordMcp;

/// Arguments for `create_category`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CreateCategoryArgs {
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
    /// Discord category name
    name: String,
}

/// Arguments: guild and category.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CategoryArgs {
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
    /// Discord category ID
    #[serde(deserialize_with = "crate::args::string")]
    category_id: String,
}

/// Arguments for `edit_category`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct EditCategoryArgs {
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
    /// Discord category ID
    #[serde(deserialize_with = "crate::args::string")]
    category_id: String,
    /// New category name
    #[serde(default)]
    name: Option<String>,
    /// New position in channel list
    #[serde(default, deserialize_with = "crate::args::opt_i64")]
    position: Option<i64>,
    /// Reason for audit log
    #[serde(default)]
    reason: Option<String>,
}

/// Arguments for `find_category`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FindCategoryArgs {
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
    /// Discord category name
    category_name: String,
}

async fn category(mcp: &DiscordMcp, guild: &str, id: &str) -> Result<Value> {
    let c = guild_channel(&mcp.discord, guild, id).await?;
    if n(&c, "type") == channel_type::CATEGORY {
        Ok(c)
    } else {
        Err(not_found("Category not found by categoryId"))
    }
}

#[tool_router(router = category_router, vis = "pub(crate)")]
impl DiscordMcp {
    #[tool(description = "Create a new category for channels")]
    async fn create_category(
        &self,
        Parameters(a): Parameters<CreateCategoryArgs>,
    ) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let name = required(&a.name, "name")?;
        let created = self
            .discord
            .post(
                &format!("/guilds/{guild}/channels"),
                &category_body(name),
                None,
            )
            .await?;
        Ok(format!(
            "Created new category: {} (ID: {})",
            s(&created, "name"),
            s(&created, "id")
        ))
    }

    #[tool(description = "Delete a category")]
    async fn delete_category(&self, Parameters(a): Parameters<CategoryArgs>) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let id = required(&a.category_id, "categoryId")?;
        let c = category(self, &guild, id).await?;
        self.discord
            .delete(&format!("/channels/{id}"), None)
            .await?;
        Ok(format!("Deleted category: {}", s(&c, "name")))
    }

    #[tool(description = "Edit a category (rename or move position)")]
    async fn edit_category(&self, Parameters(a): Parameters<EditCategoryArgs>) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let id = required(&a.category_id, "categoryId")?;
        category(self, &guild, id).await?;
        let body = Body::default()
            .opt("name", given(a.name.as_ref()))
            .opt("position", a.position)
            .non_empty("of name or position")?;
        let edited = self
            .discord
            .patch(&format!("/channels/{id}"), &body, a.reason.as_deref())
            .await?;
        Ok(format!(
            "Edited category: {} (ID: {id}), position {}",
            s(&edited, "name"),
            n(&edited, "position")
        ))
    }

    #[tool(description = "Find a category ID using name and server ID")]
    async fn find_category(&self, Parameters(a): Parameters<FindCategoryArgs>) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let wanted = required(&a.category_name, "categoryName")?;
        let channels = guild_channels(&self.discord, &guild).await?;
        let found: Vec<&Value> = channels
            .iter()
            .filter(|c| {
                n(c, "type") == channel_type::CATEGORY && s(c, "name").eq_ignore_ascii_case(wanted)
            })
            .collect();
        match found.as_slice() {
            [] => Err(not_found(format!("Category {wanted} not found"))),
            [one] => Ok(format!(
                "Retrieved category: {}, with ID: {}",
                s(one, "name"),
                s(one, "id")
            )),
            many => Err(invalid(format!(
                "Multiple categories named {wanted}: {}",
                many.iter()
                    .map(|c| s(c, "id"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ))),
        }
    }

    #[tool(description = "List of channels in a specific category")]
    async fn list_channels_in_category(
        &self,
        Parameters(a): Parameters<CategoryArgs>,
    ) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let id = required(&a.category_id, "categoryId")?;
        let c = category(self, &guild, id).await?;
        let channels = guild_channels(&self.discord, &guild).await?;
        let inside: Vec<String> = channels
            .iter()
            .filter(|ch| s(ch, "parent_id") == id)
            .map(channel_line)
            .collect();
        if inside.is_empty() {
            return Ok(format!("Category {} has no channels", s(&c, "name")));
        }
        Ok(format!(
            "Retrieved {} channels in category {}:\n{}",
            inside.len(),
            s(&c, "name"),
            inside.join("\n")
        ))
    }
}
