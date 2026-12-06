---
name: rust-coding-standards
description: Coding standards for this Rust Discord MCP server — formatting, lints, naming, documentation, error handling, unsafe policy, module structure and commit hygiene. Use whenever writing or reviewing Rust code, or committing, in this repository.
---

# Rust coding standards

## Tooling (must pass before every commit)

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

CI (`.github/workflows/ci.yml`) runs the same commands. Lints are configured
once in the root `Cargo.toml` under `[workspace.lints]`; every crate opts in
with `[lints] workspace = true`. Do not silence lints locally unless the
reason is documented on the same line.

## Language rules

- Edition 2024, `unsafe_code = "forbid"` for the whole workspace. No
  exceptions without the owner's approval.
- No global mutable state. Components own their state and are passed
  explicitly (e.g. the `DiscordClient` lives in the server struct).
- No `unwrap()`/`expect()` in library code except for invariants that are
  impossible to violate (state the invariant in the `expect` message).
- Failures are typed errors (`thiserror`), propagated with `?`. A bad tool
  argument or a Discord API error becomes an MCP tool error the client can
  read — never a `panic!`.
- Prefer `u64::from(x)` over `as` when widening (`clippy::cast_lossless`).
- Never log or echo the bot token, and never put secrets in error messages.

## Naming and structure

- One module per Discord area under `src/tools/` (`message`, `channel`,
  `role`, …), mirroring the tool groups in the README. Tool names are the
  public contract: keep them `snake_case` and identical to the upstream
  Java server.
- Argument structs are named `<Tool>Args` and derive `Deserialize` +
  `JsonSchema`; every field has a doc comment (it becomes the schema
  description).
- Discord constants (channel types, permission bits, limits) live in small
  `mod` blocks with doc comments, never as magic numbers in logic.
- Keep functions short. Visibility as narrow as possible (`pub(crate)`,
  `pub(super)`). Public API is re-exported from `lib.rs`.

## Documentation

- Every public item has a `///` doc comment (`missing_docs` is on).
- Every module starts with a `//!` comment describing what it covers.
- Document *why* for Discord API quirks and any divergence from the
  upstream Java server.
- No commented-out code, no debug `println!`. stdout is the MCP channel in
  stdio mode: log only through `tracing` to stderr.

## Tests

- Unit tests for pure helpers in a `#[cfg(test)] mod tests` at the bottom of
  the file; integration tests in `tests/`.
- Tests never hit the real Discord API.

## Performance

- Reuse one `reqwest::Client`; do not build clients per request.
- Respect Discord rate limits (429 + `retry_after`) instead of hammering.
- Measure before optimising.

## Commits and PRs

- **Author *and* commit as `TylerDev888 <212452325+TylerDev888@users.noreply.github.com>`** — never as an AI.
  No `Co-Authored-By`/`Claude-Session` trailers or AI footers in commits or
  PRs; nothing on the repository may show Claude. Set it per repository:

  ```sh
  git config user.name "TylerDev888"
  git config user.email "212452325+TylerDev888@users.noreply.github.com"
  ```

  Verify with `git log -1 --format='%an <%ae> / %cn <%ce>'`.
- Small, focused commits with an imperative subject (`message: add search_messages`).
- Each commit builds and passes `cargo test --workspace` by itself. A change
  to a shared API and its callers belong in the same commit.
- Prefix with the area: `message:`, `channel:`, `server:`, `ci:`, `docs:`.
- Never commit tokens, `.env` files or other secrets.
