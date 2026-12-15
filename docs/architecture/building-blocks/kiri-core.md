# kiri-core

The engine. Its public surface is the `pub use` lines of `lib.rs`: `Engine`, `Session`, `Turn`, and `TurnEvent`
for the interface; `serve_acp` and the ACP schema as `acp` for `kiri acp`, with `_kiri/*` extension methods when
there are any; and `start_log` for every process. Milestone: M1.

## What it never does

- It never knows which front-end is attached.
- It never runs third-party code in its own process.
- It never uses events between its own modules.

## Inner blocks

![Components of kiri-core](../diagrams/components-kiri-core.drawio.svg)

| Module | Responsibility | Requirements | Milestone |
| --- | --- | --- | --- |
| `protocol` | The ACP server on stdio: JSON-RPC framing, decoding, and answers | [FR-UI-05](../../requirements/functional/interfaces.md#fr-ui-05) | M1; IDE integration Later |
| `agent` | The turn loop; with the Claude subscription, the translation of the CLI's stream | [FR-AGT](../../requirements/functional/agent.md) | M1 |
| `provider` | The `Provider` trait (from #5, with the second provider) and one file per provider; raw SSE bytes to provider events; the catalog of well-known models | [FR-PRV](../../requirements/functional/providers.md) | M1; subscriptions Later |
| `tools` | The built-in tools: read, search, edit, write, shell | [FR-TOL](../../requirements/functional/tools.md) | M1 |
| `permissions` | Approval modes and the run / ask / block rules; the classifier | [FR-SAF-01 to 06](../../requirements/functional/safety.md) | M1; classifier Later |
| `sandbox` | The `Sandbox` trait and one implementation per OS, selected at compile time | [FR-SAF-07](../../requirements/functional/safety.md#fr-saf-07) | M1 |
| `session` | The engine and its sessions: turns, cancel, persistence and resume, subagents as child sessions | [FR-CNT-03, 04, 08](../../requirements/functional/continuity.md) | M1; rewind, messaging Later |
| `extensions` | Skills, commands, hooks, MCP servers, plugins, and trust | [FR-EXT](../../requirements/functional/extensions.md), [FR-SAF-08](../../requirements/functional/safety.md#fr-saf-08) | Later; trust M1 |

The arrows of the diagram follow from the requirements, not from code; each spec confirms its own.

**Not placed in a module yet:** the built-in gate ([FR-GAT](../../requirements/functional/gate.md)) and
persistent memory ([FR-CNT-05](../../requirements/functional/continuity.md#fr-cnt-05)). ADR 0001 names seven
modules and neither is among them; the spec of each decides where it lives.

`env.rs` is the only file that reads the environment. Each process reads its configuration through it once, at
start, and finds the home directory through it. `home.rs` secures `~/.kiri`, and `log.rs` writes `logs/kiri.jsonl`.
The tree of every module is in `crates/kiri-core/AGENTS.md`.

## Changing it safely

- A new provider is one folder in `provider/` plus its registration. A new native model is one row of `provider/catalog.rs`.
- A new OS sandbox is one file in `sandbox/`.
- A trait needs two real implementations: today `Provider` and `Sandbox` only.
- Anything an interface needs enters through a `pub use` line of `lib.rs`; everything else stays `pub(crate)`.
