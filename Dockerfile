FROM docker.io/library/rust:1-slim AS build
RUN apt-get update && apt-get install -y --no-install-recommends cmake clang && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY Cargo.toml Cargo.lock clippy.toml ./
COPY src ./src
RUN cargo build --release --locked

FROM docker.io/library/debian:stable-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates wget && rm -rf /var/lib/apt/lists/* \
    && useradd --system --no-create-home app
COPY --from=build /app/target/release/discord-mcp /usr/local/bin/discord-mcp
# Run as an unprivileged user so a compromised dependency can't act as root.
USER app
ENV DISCORD_TOKEN="" \
    DISCORD_GUILD_ID="" \
    MCP_HOST=0.0.0.0 \
    MCP_PORT=8085
EXPOSE 8085
# No HEALTHCHECK here: stdio mode has no HTTP endpoint. docker-compose.yml defines one for HTTP mode.
ENTRYPOINT ["discord-mcp"]
