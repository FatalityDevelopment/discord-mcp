<p align="center">
  <img src="docs/discord.png" alt="The Discord logo" width="800">
</p>

# discord-mcp (Rust)

A [Model Context Protocol](https://modelcontextprotocol.io) server for the Discord API, written in Rust.
It is a port of [SaseQ/discord-mcp](https://github.com/SaseQ/discord-mcp) (Java/JDA) and keeps the
same tool names and parameters, so existing MCP client setups keep working.

Differences from the Java server:

- A single static binary with no JVM, built on the official Rust MCP SDK ([`rmcp`](https://crates.io/crates/rmcp)).
- Talks to Discord over REST only, with no gateway connection or member cache. Results are never stale,
  and archived threads work in every tool without calling `list_threads` first.
- Tool arguments accept native JSON types (`true`, `5`) as well as the strings the Java server required (`"true"`, `"5"`).
- Tool failures come back as readable MCP tool errors.

## Configuration

| Variable | Default | Meaning |
|---|---|---|
| `DISCORD_TOKEN` | required | Bot token |
| `DISCORD_GUILD_ID` | none | Default server, so `guildId` can be omitted |
| `MCP_TRANSPORT` | `stdio` | `stdio` or `http` (`SPRING_PROFILES_ACTIVE=http` is also honoured) |
| `MCP_HOST` | `127.0.0.1` | HTTP bind address (`0.0.0.0` in Docker) |
| `MCP_PORT` / `PORT` | `8085` | HTTP port |
| `MCP_ALLOWED_HOSTS` | none | Extra `Host` header values to accept, comma-separated (`*` = any). `localhost`/`127.0.0.1` are always allowed |
| `DISCORD_UPLOAD_DIR` | none | The only folder `send_message` and `create_forum_post` may attach files from. File uploads are off when unset |
| `RUST_LOG` | `info` | Log filter. Logs always go to stderr |

The bot needs the **Server Members** privileged intent enabled in the Developer Portal for
member search, plus the permissions of the tools you use (e.g. Manage Channels, Manage Roles).

## Running

### From source

```sh
cargo build --release
DISCORD_TOKEN=... MCP_TRANSPORT=http ./target/release/discord-mcp
```

The HTTP endpoint is `http://localhost:8085/mcp`, and the health check is `/health` (also `/actuator/health`).

### Docker Compose

```sh
cp .env.example .env   # fill in DISCORD_TOKEN
docker compose up -d --build
```

## Connecting a client

HTTP (one shared server):

```json
{ "mcpServers": { "discord-mcp": { "url": "http://localhost:8085/mcp" } } }
```

```sh
claude mcp add discord-mcp --transport http http://localhost:8085/mcp
```

stdio (one process per client session):

```json
{
  "mcpServers": {
    "discord-mcp": {
      "command": "/absolute/path/to/discord-mcp",
      "env": { "DISCORD_TOKEN": "<TOKEN>", "DISCORD_GUILD_ID": "<OPTIONAL_SERVER_ID>" }
    }
  }
}
```

## Tools

- **Server:** `get_server_info`, `get_onboarding`, `update_onboarding`
- **Users and DMs:** `get_user_id_by_name`, `get_member_by_id`, `search_members`, `send_private_message`, `edit_private_message`, `delete_private_message`, `read_private_messages`
- **Messages:** `send_message`, `edit_message`, `delete_message`, `read_messages`, `search_messages`, `add_reaction`, `remove_reaction`, `get_attachment`, `get_message`, `get_message_replies`, `set_message_image`
- **Channels:** `create_text_channel`, `edit_text_channel`, `delete_channel`, `find_channel`, `list_channels`, `get_channel_info`, `move_channel`
- **Categories:** `create_category`, `edit_category`, `delete_category`, `find_category`, `list_channels_in_category`
- **Webhooks:** `create_webhook`, `delete_webhook`, `list_webhooks`, `send_webhook_message`
- **Roles:** `list_roles`, `create_role`, `edit_role`, `delete_role`, `assign_role`, `remove_role`
- **Moderation:** `kick_member`, `ban_member`, `unban_member`, `timeout_member`, `remove_timeout`, `set_nickname`, `get_bans`
- **Voice and stage:** `create_voice_channel`, `create_stage_channel`, `edit_voice_channel`, `move_member`, `disconnect_member`, `modify_voice_state`
- **Scheduled events:** `create_guild_scheduled_event`, `edit_guild_scheduled_event`, `delete_guild_scheduled_event`, `list_guild_scheduled_events`, `get_guild_scheduled_event_users`
- **Permission overwrites:** `list_channel_permission_overwrites`, `upsert_role_channel_permissions`, `upsert_member_channel_permissions`, `delete_channel_permission_overwrite`
- **Invites:** `create_invite`, `list_invites`, `delete_invite`, `get_invite_details`
- **Threads:** `list_active_threads`, `list_threads`, `get_thread_info`
- **Forums:** `create_forum_channel`, `edit_forum_channel`, `list_forum_channels`, `get_forum_channel_info`, `list_forum_tags`, `create_forum_post`, `list_forum_posts`, `modify_forum_post`
- **Emojis:** `list_emojis`, `get_emoji_details`, `create_emoji`, `edit_emoji`, `delete_emoji`

Additions to upstream tools: `send_message` and `create_forum_post` take an optional `files` list (local files, attached to the message; needs `DISCORD_UPLOAD_DIR`), and `edit_forum_channel` can replace a forum's `tags` (a JSON list; tags that keep their name keep their ID) and set its `defaultReaction`. `get_onboarding` and `update_onboarding` are new: they read and replace the server's onboarding questions and default channels.

`set_message_image` is not in the upstream Java server: it shows an image (such as box art) on one of the bot's messages as an embed, without touching the message text, so it also works on messages already at the 2,000-character limit.

Permission names accept the Discord API spelling (`SEND_MESSAGES`) and the JDA spelling (`MESSAGE_SEND`).

## Development

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

The tests drive the server through a real MCP client against a mock Discord API, so they never contact Discord.
See [.claude/skills/rust-coding-standards/SKILL.md](.claude/skills/rust-coding-standards/SKILL.md) for the coding and commit rules.

## License

MIT. Based on SaseQ/discord-mcp.

Discord and its logo are trademarks of Discord Inc. This project is not affiliated with or endorsed by Discord.
