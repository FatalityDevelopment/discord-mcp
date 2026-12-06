//! Channel webhooks.

use rmcp::{handler::server::wrapper::Parameters, tool, tool_router};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::args::required;
use crate::discord::{into_array, s, str_field};
use crate::error::{Error, Result, invalid};
use crate::server::DiscordMcp;

/// Hosts that serve Discord webhooks. Anything else is refused so the tool
/// cannot be used to make the server call arbitrary URLs.
const WEBHOOK_HOSTS: &[&str] = &[
    "discord.com",
    "discordapp.com",
    "ptb.discord.com",
    "canary.discord.com",
];

/// Checks that a URL is a Discord webhook URL and returns it normalised.
fn webhook_url(input: &str) -> Result<reqwest::Url> {
    let url =
        reqwest::Url::parse(input.trim()).map_err(|_| invalid("webhookUrl is not a valid URL"))?;
    let host_ok = url.host_str().is_some_and(|h| WEBHOOK_HOSTS.contains(&h));
    if url.scheme() != "https" || !host_ok || !url.path().starts_with("/api/webhooks/") {
        return Err(invalid(
            "webhookUrl must be a Discord webhook URL such as https://discord.com/api/webhooks/<id>/<token>",
        ));
    }
    Ok(url)
}

fn full_url(webhook: &Value) -> String {
    match str_field(webhook, "token") {
        Some(token) => format!(
            "https://discord.com/api/webhooks/{}/{token}",
            s(webhook, "id")
        ),
        None => "(no URL: not created by this bot)".to_owned(),
    }
}

/// Arguments for `create_webhook`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CreateWebhookArgs {
    /// Discord channel ID
    #[serde(deserialize_with = "crate::args::string")]
    channel_id: String,
    /// Webhook name
    name: String,
}

/// Arguments for `delete_webhook`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DeleteWebhookArgs {
    /// Discord webhook ID
    #[serde(deserialize_with = "crate::args::string")]
    webhook_id: String,
}

/// Arguments for `list_webhooks`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ListWebhooksArgs {
    /// Discord channel ID
    #[serde(deserialize_with = "crate::args::string")]
    channel_id: String,
}

/// Arguments for `send_webhook_message`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SendWebhookArgs {
    /// Discord webhook link
    webhook_url: String,
    /// Message content
    message: String,
}

#[tool_router(router = webhook_router, vis = "pub(crate)")]
impl DiscordMcp {
    #[tool(description = "Create a new webhook on a specific channel")]
    async fn create_webhook(&self, Parameters(a): Parameters<CreateWebhookArgs>) -> Result<String> {
        let channel = required(&a.channel_id, "channelId")?;
        let name = required(&a.name, "name")?;
        let hook = self
            .discord
            .post(
                &format!("/channels/{channel}/webhooks"),
                &json!({ "name": name }),
                None,
            )
            .await?;
        Ok(format!(
            "Created {} webhook (ID: {}): {}",
            s(&hook, "name"),
            s(&hook, "id"),
            full_url(&hook)
        ))
    }

    #[tool(description = "Delete a webhook")]
    async fn delete_webhook(&self, Parameters(a): Parameters<DeleteWebhookArgs>) -> Result<String> {
        let id = required(&a.webhook_id, "webhookId")?;
        let hook = self.discord.get(&format!("/webhooks/{id}")).await?;
        self.discord
            .delete(&format!("/webhooks/{id}"), None)
            .await?;
        Ok(format!("Deleted {} webhook", s(&hook, "name")))
    }

    #[tool(description = "List of webhooks on a specific channel")]
    async fn list_webhooks(&self, Parameters(a): Parameters<ListWebhooksArgs>) -> Result<String> {
        let channel = required(&a.channel_id, "channelId")?;
        let hooks = into_array(
            self.discord
                .get(&format!("/channels/{channel}/webhooks"))
                .await?,
        );
        if hooks.is_empty() {
            return Ok("No webhooks found".to_owned());
        }
        let lines: Vec<String> = hooks
            .iter()
            .map(|h| {
                format!(
                    "- (ID: {}) **[{}]** {}",
                    s(h, "id"),
                    s(h, "name"),
                    full_url(h)
                )
            })
            .collect();
        Ok(format!(
            "**{} webhooks:**\n{}",
            hooks.len(),
            lines.join("\n")
        ))
    }

    #[tool(description = "Send a message via webhook")]
    async fn send_webhook_message(
        &self,
        Parameters(a): Parameters<SendWebhookArgs>,
    ) -> Result<String> {
        let mut url = webhook_url(&a.webhook_url)?;
        required(&a.message, "message")?;
        url.query_pairs_mut().append_pair("wait", "true");
        let response = self
            .discord
            .http()
            .post(url)
            .json(&json!({ "content": a.message }))
            .send()
            .await?;
        let status = response.status();
        let body: Value = response.json().await.unwrap_or(Value::Null);
        if !status.is_success() {
            return Err(Error::Api {
                status: status.as_u16(),
                code: body.get("code").and_then(Value::as_u64),
                message: s(&body, "message").to_owned(),
            });
        }
        Ok(format!(
            "Message sent successfully via webhook (message ID: {})",
            s(&body, "id")
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_discord_webhook_urls_are_accepted() {
        assert!(webhook_url("https://discord.com/api/webhooks/1/abc").is_ok());
        assert!(webhook_url("https://canary.discord.com/api/webhooks/1/abc").is_ok());
        assert!(webhook_url("http://discord.com/api/webhooks/1/abc").is_err());
        assert!(webhook_url("https://evil.example/api/webhooks/1/abc").is_err());
        assert!(webhook_url("https://discord.com/api/users/@me").is_err());
        assert!(webhook_url("not a url").is_err());
    }
}
