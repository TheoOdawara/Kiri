# kiri

The binary. It holds no engine logic: each subcommand wires `kiri-core` and `kiri-tui` into one process role.
Milestone: M1.

| Invocation | Role | Milestone |
| --- | --- | --- |
| `kiri` | Opens the interactive interface on a new session; resuming one of its directory arrives with FR-CNT-03 | M1 |
| `kiri -p` | Headless: one prompt, text or JSON output | Later |
| `kiri acp` | Serves ACP to an IDE on stdin and stdout | M1; IDE integration Later |

Every invocation starts the log, reads the configuration, and runs the engine in its own process.

## What it never does

- It never holds engine logic: a turn, a tool, or a provider call belongs to `kiri-core`.
