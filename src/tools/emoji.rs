//! Custom guild emojis.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use rmcp::{handler::server::wrapper::Parameters, tool, tool_router};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;

use super::GuildArgs;
use super::channel::Body;
use crate::args::{csv, given, required};
use crate::discord::{b, into_array, s};
use crate::error::{Result, invalid};
use crate::server::DiscordMcp;

/// Largest emoji image Discord accepts.
const MAX_EMOJI_BYTES: usize = 256 * 1024;

/// Detects the image type from its first bytes.
fn sniff_mime(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [0xFF, 0xD8, 0xFF, ..] => Some("image/jpeg"),
        [b'G', b'I', b'F', b'8', ..] => Some("image/gif"),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some("image/webp"),
        _ => None,
    }
}

/// Checks image bytes and wraps them in a data URI.
fn data_uri(bytes: &[u8]) -> Result<String> {
    if bytes.len() > MAX_EMOJI_BYTES {
        return Err(invalid(format!(
            "Image is {} bytes; emojis must be at most 256KB",
            bytes.len()
        )));
    }
    let mime = sniff_mime(bytes).ok_or_else(|| invalid("Image must be PNG, JPEG, GIF or WEBP"))?;
    Ok(format!("data:{mime};base64,{}", STANDARD.encode(bytes)))
}

/// Accepts a data URI or raw base64 and returns a validated data URI.
fn image_from_base64(input: &str) -> Result<String> {
    let trimmed = input.trim();
    let payload = match trimmed.strip_prefix("data:") {
        Some(rest) => rest
            .split_once(";base64,")
            .map(|(_, data)| data)
            .ok_or_else(|| {
                invalid("image data URI must be base64 encoded (data:image/png;base64,...)")
            })?,
        None => trimmed,
    };
    let cleaned: String = payload.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = STANDARD
        .decode(cleaned)
        .map_err(|_| invalid("image is not valid base64"))?;
    data_uri(&bytes)
}

fn valid_name(name: &str) -> Result<&str> {
    let ok = (2..=32).contains(&name.len())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if ok {
        Ok(name)
    } else {
        Err(invalid(
            "Emoji name must be 2-32 characters: letters, digits and underscores only",
        ))
    }
}

fn emoji_line(e: &Value) -> String {
    let animated = b(e, "animated");
    let roles: Vec<&str> = e
        .get("roles")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    format!(
        "- <{}:{}:{}> **{}** (ID: {}) | Animated: {animated} | Available: {} | Managed: {} | Restricted to role IDs: {}",
        if animated { "a" } else { "" },
        s(e, "name"),
        s(e, "id"),
        s(e, "name"),
        s(e, "id"),
        e.get("available").and_then(Value::as_bool).unwrap_or(true),
        b(e, "managed"),
        if roles.is_empty() {
            "everyone".to_owned()
        } else {
            roles.join(", ")
        },
    )
}

/// Arguments: guild and emoji.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct EmojiArgs {
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
    /// ID of the emoji
    #[serde(deserialize_with = "crate::args::string")]
    emoji_id: String,
}

/// Arguments for `create_emoji`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CreateEmojiArgs {
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
    /// Emoji name (2-32 chars, alphanumeric and underscores only)
    name: String,
    /// Image as base64 Data URI (e.g. data:image/png;base64,...) or raw base64 string
    #[serde(default)]
    image: Option<String>,
    /// Direct URL to the image file (alternative to base64 image)
    #[serde(default)]
    image_url: Option<String>,
    /// Comma-separated role IDs to restrict emoji usage (empty = everyone)
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    roles: Option<String>,
}

/// Arguments for `edit_emoji`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct EditEmojiArgs {
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
    /// ID of the emoji to edit
    #[serde(deserialize_with = "crate::args::string")]
    emoji_id: String,
    /// New name for the emoji
    #[serde(default)]
    name: Option<String>,
    /// Comma-separated role IDs to restrict usage (empty string = unrestrict for everyone)
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    roles: Option<String>,
}

impl DiscordMcp {
    /// Downloads an image, refusing anything over the emoji size limit.
    async fn download_image(&self, url: &str) -> Result<String> {
        let parsed =
            reqwest::Url::parse(url.trim()).map_err(|_| invalid("imageUrl is not a valid URL"))?;
        if !matches!(parsed.scheme(), "http" | "https") {
            return Err(invalid("imageUrl must be an http(s) URL"));
        }
        let mut response = self
            .discord
            .http()
            .get(parsed)
            .send()
            .await?
            .error_for_status()?;
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            bytes.extend_from_slice(&chunk);
            if bytes.len() > MAX_EMOJI_BYTES {
                return Err(invalid("Image at imageUrl is larger than 256KB"));
            }
        }
        data_uri(&bytes)
    }
}

#[tool_router(router = emoji_router, vis = "pub(crate)")]
impl DiscordMcp {
    #[tool(description = "List all custom emojis on the server")]
    async fn list_emojis(&self, Parameters(a): Parameters<GuildArgs>) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let emojis = into_array(self.discord.get(&format!("/guilds/{guild}/emojis")).await?);
        if emojis.is_empty() {
            return Ok("No custom emojis on this server".to_owned());
        }
        Ok(format!(
            "**{} custom emojis:**\n{}",
            emojis.len(),
            emojis.iter().map(emoji_line).collect::<Vec<_>>().join("\n")
        ))
    }

    #[tool(description = "Get detailed information about a specific custom emoji")]
    async fn get_emoji_details(&self, Parameters(a): Parameters<EmojiArgs>) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let id = required(&a.emoji_id, "emojiId")?;
        let e = self
            .discord
            .get(&format!("/guilds/{guild}/emojis/{id}"))
            .await?;
        let ext = if b(&e, "animated") { "gif" } else { "png" };
        let creator = e.get("user").map_or_else(
            || "unknown".to_owned(),
            |u| format!("{} (ID: {})", s(u, "username"), s(u, "id")),
        );
        Ok(format!(
            "**Emoji details:**\n{}\n- Image: https://cdn.discordapp.com/emojis/{id}.{ext}\n- Created by: {creator}\n- Created: {}",
            emoji_line(&e),
            crate::model::snowflake_time(id),
        ))
    }

    #[tool(
        description = "Upload a new custom emoji to the server. Provide image as base64 (Data URI or raw) OR a direct image URL. Max 256KB"
    )]
    async fn create_emoji(&self, Parameters(a): Parameters<CreateEmojiArgs>) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let name = valid_name(required(&a.name, "name")?)?;
        let image = match (given(a.image.as_ref()), given(a.image_url.as_ref())) {
            (Some(_), Some(_)) => {
                return Err(invalid("Provide either image or imageUrl, not both"));
            }
            (Some(data), None) => image_from_base64(data)?,
            (None, Some(url)) => self.download_image(url).await?,
            (None, None) => return Err(invalid("Provide image (base64) or imageUrl")),
        };
        let body = Body::default()
            .set("name", name)
            .set("image", image)
            .opt("roles", given(a.roles.as_ref()).map(csv))
            .value();
        let e = self
            .discord
            .post(&format!("/guilds/{guild}/emojis"), &body, None)
            .await?;
        Ok(format!("Created emoji:\n{}", emoji_line(&e)))
    }

    #[tool(description = "Edit an existing emoji's name or role restrictions")]
    async fn edit_emoji(&self, Parameters(a): Parameters<EditEmojiArgs>) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let id = required(&a.emoji_id, "emojiId")?;
        let name = given(a.name.as_ref()).map(valid_name).transpose()?;
        let body = Body::default()
            .opt("name", name)
            .opt("roles", a.roles.as_deref().map(csv))
            .non_empty("of name or roles")?;
        let e = self
            .discord
            .patch(&format!("/guilds/{guild}/emojis/{id}"), &body, None)
            .await?;
        Ok(format!("Updated emoji:\n{}", emoji_line(&e)))
    }

    #[tool(description = "Permanently delete a custom emoji from the server")]
    async fn delete_emoji(&self, Parameters(a): Parameters<EmojiArgs>) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let id = required(&a.emoji_id, "emojiId")?;
        let e = self
            .discord
            .get(&format!("/guilds/{guild}/emojis/{id}"))
            .await?;
        self.discord
            .delete(&format!("/guilds/{guild}/emojis/{id}"), None)
            .await?;
        Ok(format!("Deleted emoji {} (ID: {id})", s(&e, "name")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

    #[test]
    fn base64_images_are_validated() {
        let raw = STANDARD.encode(PNG);
        assert!(
            image_from_base64(&raw)
                .unwrap()
                .starts_with("data:image/png;base64,")
        );
        assert!(image_from_base64(&format!("data:image/png;base64,{raw}")).is_ok());
        assert!(image_from_base64("data:image/png,abc").is_err());
        assert!(image_from_base64("!!!").is_err());
        assert!(image_from_base64(&STANDARD.encode(b"plain text")).is_err());
        assert!(data_uri(&vec![0x89; MAX_EMOJI_BYTES + 1]).is_err());
    }

    #[test]
    fn emoji_names() {
        assert!(valid_name("party_cat").is_ok());
        assert!(valid_name("a").is_err());
        assert!(valid_name("bad-name").is_err());
    }
}
