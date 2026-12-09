//! End-to-end tests: an MCP client talks to the server over an in-memory
//! pipe, and the server talks to a mock Discord API on localhost. Nothing
//! here reaches the real Discord.

// Test helpers outside #[test] fns: a failed unwrap is a failed test, which is what we want.
#![allow(clippy::unwrap_used)]

use std::sync::{Arc, Mutex};

use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::routing::{get, post};
use axum::{Json, Router};
use discord_mcp::{Discord, DiscordMcp};
use rmcp::ServiceExt;
use rmcp::model::{CallToolRequestParams, CallToolResult, ClientConfig};
use serde_json::{Value, json};

/// Every tool of the upstream Java server, which this port must keep.
const UPSTREAM_TOOLS: &[&str] = &[
    "get_server_info",
    "get_user_id_by_name",
    "get_member_by_id",
    "search_members",
    "send_private_message",
    "edit_private_message",
    "delete_private_message",
    "read_private_messages",
    "send_message",
    "edit_message",
    "delete_message",
    "read_messages",
    "search_messages",
    "add_reaction",
    "remove_reaction",
    "get_attachment",
    "get_message",
    "get_message_replies",
    "create_text_channel",
    "edit_text_channel",
    "delete_channel",
    "find_channel",
    "list_channels",
    "get_channel_info",
    "move_channel",
    "create_category",
    "edit_category",
    "delete_category",
    "find_category",
    "list_channels_in_category",
    "create_webhook",
    "delete_webhook",
    "list_webhooks",
    "send_webhook_message",
    "list_roles",
    "create_role",
    "edit_role",
    "delete_role",
    "assign_role",
    "remove_role",
    "kick_member",
    "ban_member",
    "unban_member",
    "timeout_member",
    "remove_timeout",
    "set_nickname",
    "get_bans",
    "create_voice_channel",
    "create_stage_channel",
    "edit_voice_channel",
    "move_member",
    "disconnect_member",
    "modify_voice_state",
    "create_guild_scheduled_event",
    "edit_guild_scheduled_event",
    "delete_guild_scheduled_event",
    "list_guild_scheduled_events",
    "get_guild_scheduled_event_users",
    "list_channel_permission_overwrites",
    "upsert_role_channel_permissions",
    "upsert_member_channel_permissions",
    "delete_channel_permission_overwrite",
    "create_invite",
    "list_invites",
    "delete_invite",
    "get_invite_details",
    "list_active_threads",
    "list_threads",
    "get_thread_info",
    "create_forum_channel",
    "edit_forum_channel",
    "list_forum_channels",
    "get_forum_channel_info",
    "list_forum_tags",
    "create_forum_post",
    "list_forum_posts",
    "modify_forum_post",
    "list_emojis",
    "get_emoji_details",
    "create_emoji",
    "edit_emoji",
    "delete_emoji",
];

/// Tools this port adds on top of the upstream set.
const EXTRA_TOOLS: &[&str] = &["set_message_image", "get_onboarding", "update_onboarding"];

/// Requests the mock received: (method + path, headers, body).
type Log = Arc<Mutex<Vec<(String, HeaderMap, Value)>>>;

async fn mock_discord() -> (String, Log) {
    let log: Log = Arc::default();
    let app = Router::new()
        .route(
            "/channels/{id}",
            get(|Path(id): Path<String>| async move {
                Json(json!({ "id": id, "guild_id": "100", "type": 0, "name": "general" }))
            }),
        )
        .route(
            "/channels/{id}/messages",
            post(
                |State(log): State<Log>, Path(id): Path<String>, headers: HeaderMap, Json(body): Json<Value>| async move {
                    log.lock().unwrap().push((format!("POST /channels/{id}/messages"), headers, body));
                    Json(json!({ "id": "555", "channel_id": id }))
                },
            )
            .get(|Query(q): Query<Vec<(String, String)>>| async move {
                // Newest first, like Discord. Only answer the first page.
                if q.iter().any(|(k, _)| k == "before") {
                    return Json(json!([]));
                }
                Json(json!([
                    { "id": "3", "type": 19, "content": "Re: hello", "timestamp": "t3",
                      "author": { "id": "9", "username": "amy" }, "message_reference": { "message_id": "1" } },
                    { "id": "2", "type": 0, "content": "unrelated", "timestamp": "t2",
                      "author": { "id": "8", "username": "bob" } },
                    { "id": "1", "type": 0, "content": "Hello world", "timestamp": "t1",
                      "author": { "id": "8", "username": "bob" } }
                ]))
            }),
        )
        .route(
            "/guilds/{g}/roles",
            get(|| async {
                Json(json!([{ "id": "1", "name": "@everyone", "color": 0, "position": 0, "permissions": "1024" },
                            { "id": "2", "name": "Mod", "color": 16_711_680, "position": 1, "permissions": "8194" }]))
            }),
        )
        .route(
            "/guilds/{g}/members/{u}",
            axum::routing::patch(
                |State(log): State<Log>, Path((g, u)): Path<(String, String)>, headers: HeaderMap, Json(body): Json<Value>| async move {
                    log.lock().unwrap().push((format!("PATCH /guilds/{g}/members/{u}"), headers, body));
                    Json(json!({ "mute": true, "deaf": false }))
                },
            ),
        )
        .with_state(log.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{addr}"), log)
}

struct Harness {
    client: rmcp::service::RunningService<rmcp::RoleClient, ClientConfig>,
    log: Log,
}

impl Harness {
    async fn new(default_guild: Option<&str>) -> Self {
        let (base, log) = mock_discord().await;
        let discord = Discord::new("test-token", default_guild.map(str::to_owned))
            .unwrap()
            .with_api_base(base);
        let (server_io, client_io) = tokio::io::duplex(1 << 16);
        tokio::spawn(async move {
            let running = DiscordMcp::new(discord).serve(server_io).await.unwrap();
            running.waiting().await.unwrap();
        });
        let client = ClientConfig::default().serve(client_io).await.unwrap();
        Self { client, log }
    }

    async fn call(&self, name: &str, args: Value) -> CallToolResult {
        let Value::Object(map) = args else {
            panic!("args must be an object")
        };
        self.client
            .call_tool(CallToolRequestParams::new(name.to_owned()).with_arguments(map))
            .await
            .unwrap()
    }
}

fn text(result: &CallToolResult) -> String {
    result
        .content
        .iter()
        .filter_map(|c| c.as_text().map(|t| t.text.clone()))
        .collect::<Vec<_>>()
        .join("\n")
}

#[tokio::test]
async fn exposes_every_upstream_tool_with_schemas() {
    let h = Harness::new(None).await;
    let tools = h.client.list_all_tools().await.unwrap();
    let names: Vec<&str> = tools.iter().map(|t| t.name.as_ref()).collect();
    for expected in UPSTREAM_TOOLS.iter().chain(EXTRA_TOOLS) {
        assert!(names.contains(expected), "missing tool {expected}");
    }
    assert_eq!(
        names.len(),
        UPSTREAM_TOOLS.len() + EXTRA_TOOLS.len(),
        "unexpected extra tools: {names:?}"
    );
    let send = tools.iter().find(|t| t.name == "send_message").unwrap();
    let schema = serde_json::to_value(&send.input_schema).unwrap();
    assert!(schema["properties"]["channelId"].is_object(), "{schema}");
    for t in &tools {
        assert!(
            t.description.as_ref().is_some_and(|d| !d.is_empty()),
            "{} has no description",
            t.name
        );
    }
}

#[tokio::test]
async fn send_message_posts_content_with_bot_auth() {
    let h = Harness::new(None).await;
    let result = h
        .call(
            "send_message",
            json!({ "channelId": "42", "message": "hi there" }),
        )
        .await;
    assert_ne!(result.is_error, Some(true), "{}", text(&result));
    assert_eq!(
        text(&result),
        "Message sent successfully. Message link: https://discord.com/channels/100/42/555"
    );
    let log = h.log.lock().unwrap();
    let (route, headers, body) = &log[0];
    assert_eq!(route, "POST /channels/42/messages");
    assert_eq!(headers["authorization"], "Bot test-token");
    assert_eq!(body, &json!({ "content": "hi there" }));
}

#[tokio::test]
async fn search_messages_scans_and_reports_coverage() {
    let h = Harness::new(None).await;
    let result = h
        .call(
            "search_messages",
            json!({ "channelId": "42", "searchText": "HELLO" }),
        )
        .await;
    let out = text(&result);
    assert!(out.starts_with("**Found 2 messages containing \"HELLO\" (scanned 3 messages, the whole history was scanned)"), "{out}");
    assert!(
        out.contains("(ID: 3) **[amy]** (Author ID: 9) `t3` [Reply to: 1]"),
        "{out}"
    );
}

#[tokio::test]
async fn invalid_arguments_become_readable_tool_errors() {
    let h = Harness::new(None).await;
    let result = h
        .call(
            "read_messages",
            json!({ "channelId": "42", "before": "1", "after": "2" }),
        )
        .await;
    assert_eq!(result.is_error, Some(true));
    assert_eq!(
        text(&result),
        "before, after, and around are mutually exclusive; provide only one"
    );

    let result = h.call("list_roles", json!({})).await;
    assert_eq!(result.is_error, Some(true));
    assert!(text(&result).contains("DISCORD_GUILD_ID"));
}

#[tokio::test]
async fn default_guild_and_string_booleans_are_accepted() {
    let h = Harness::new(Some("100")).await;
    let roles = text(&h.call("list_roles", json!({})).await);
    assert!(
        roles.contains("**Mod** (ID: 2) | Color: #FF0000 | Position: 1"),
        "{roles}"
    );
    assert!(
        roles.contains("Permissions: KICK_MEMBERS, MANAGE_MESSAGES"),
        "{roles}"
    );

    let result = h
        .call(
            "modify_voice_state",
            json!({ "userId": "7", "mute": "true" }),
        )
        .await;
    assert_ne!(result.is_error, Some(true), "{}", text(&result));
    let log = h.log.lock().unwrap();
    let (route, _, body) = log.last().unwrap();
    assert_eq!(route, "PATCH /guilds/100/members/7");
    assert_eq!(body, &json!({ "mute": true }));
}
