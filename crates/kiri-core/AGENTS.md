# `kiri-core`: shape and rules

Layers on the root `AGENTS.md`. Shape decided in ADR 0004; capabilities and process model in ADR 0001 and ADR 0003.

## Tree

```text
src/
├── lib.rs                     the public surface: `pub use` lines only
├── env.rs                     the only reader of the environment: KIRI_*, HOME, and USERPROFILE; owns ConfigError
├── home.rs                    ~/.kiri: created and restricted to its owner
├── log.rs                     JSON lines in ~/.kiri/logs, rotated at 10 MiB
├── session/
│   ├── mod.rs                 Engine, Session, PromptError, and the state a session shares with its turn
│   ├── turn.rs                Turn and TurnEvent, what a client receives
│   ├── conversation.rs        Message and Role
│   └── id.rs                  UUIDv7
├── agent/
│   ├── mod.rs                 run_turn: prompt, provider, and the turn's end
│   └── batching.rs            provider events into batches of about 10 ms, sent as ACP session updates
├── provider/
│   ├── mod.rs                 ProviderEvent, ReplyEnd, and ProviderError, what the agent receives
│   ├── catalog.rs             well-known models and their reasoning settings
│   └── openai_compatible/
│       ├── mod.rs             the client, its timeouts, send, and the endpoint's errors
│       ├── request.rs         the Chat Completions body
│       └── stream.rs          the streamed reply and its SSE chunks
└── protocol/
    ├── mod.rs                 serve_stdio
    ├── acp.rs                 the server: ACP methods on the engine
    ├── jsonrpc.rs             JSON-RPC envelopes
    └── framing.rs             one message per line, up to 16 MiB
```

`tools/`, `permissions/`, `sandbox/`, and `extensions/` are created by the spec that first needs each one.

## Rules

- **A module with submodules is a folder with `mod.rs`.** A module with none is one file.
- **The public surface is `lib.rs`:** `acp` (the ACP v1 schema), `ConfigError`, `HomeError`, `LogWarning`,
  `start_log`, `serve_acp`, `Engine`, `PromptError`, `Session`, `Turn`, and `TurnEvent`. Every module is private.
  An item outside that list is `pub(crate)` or narrower.
- **Only `env.rs` reads the environment.** Another module asks `env.rs` for the value.
- **Nothing here prints.** A failure returns an error. A failure Kiri survives returns a warning, like `LogWarning`,
  and `kiri` prints it.
- **Modules call each other directly.** Events exist only at the engine's boundary: `TurnEvent`, and ACP for an IDE.
- **A trait exists only with two real implementations.** `Provider` arrives with the second provider, and `Sandbox`
  with `sandbox/`.
- **Tests stay in the file they test**, in `#[cfg(test)] mod tests`. End-to-end tests run the binary from
  `crates/kiri/tests/`.
