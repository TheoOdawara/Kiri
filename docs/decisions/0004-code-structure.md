# 0004. Code structure and conventions

- Status: accepted
- Date: 2026-12-14

Amends points 3 and 4 of [ADR 0001](0001-architecture.md): it fixes the inner shape of the crates and modules they name.

## Context

ADR 0001 split `kiri-core` by capability and fixed its public surface. The code built since drifted from both:

- `env.rs` and `logging.rs` sat beside the capability modules. The catalog and `env.rs` imported each other.
- `session.rs` held the engine, the turn handle, the conversation, and the session ID. `agent.rs` held the
  10 ms batching.
- The public surface was three whole modules, and nothing checked what leaked out of them.
- Nothing wrote the tree down or checked it, so each session placed code its own way.

The product owner decided the shape one point at a time, against the Clinicore API's shape (ADR 0026 of that
repository), and kept what fits a single binary with an engine library.

## Decision

The tree and the rules for `kiri-core` live in `crates/kiri-core/AGENTS.md`.
A tool enforces each rule below.

| Rule | Enforced by |
| --- | --- |
| A module with submodules is a folder with `mod.rs` | `clippy::self_named_module_files = "deny"` |
| `kiri-core`'s public surface is the `pub use` lines of `lib.rs`; every module is private | `unreachable_pub = "deny"` |
| Only `kiri-core`'s `env.rs` reads the environment | `disallowed-methods` in `clippy.toml`, allowed by `#[expect]` in `env.rs` only |
| `kiri-core` never writes to the terminal; it returns errors and warnings, and `kiri` prints them | `clippy::print_stdout` and `print_stderr` denied in `kiri-core` |
| `kiri-core` depends on no other Kiri crate | Cargo, which refuses the cycle |

`kiri-core` is split by the capabilities of ADR 0001:

- `session/`: the engine, the turn handle, the conversation, and the session ID.
- `agent/`: the turn loop, and the batching of provider events into session updates.
- `provider/`: the types the agent receives, the catalog, and one folder per provider.
- `protocol/`: the ACP server, the JSON-RPC envelopes, and the line framing.
- At the root, beside them: `env.rs` reads the environment, `home.rs` secures `~/.kiri`, and `log.rs` writes the log.

`tools/`, `permissions/`, `sandbox/`, and `extensions/` are created by the spec that first needs each one.

`kiri-tui` exposes only `run(engine)`, and the interface it runs stays private. `kiri` stays one `main.rs` until a
second subcommand needs its own file.

## Consequences

Easier:

- A reader finds the streaming pipeline of ADR 0001 in three files: `provider/openai_compatible/stream.rs`,
  `agent/batching.rs`, and `session/turn.rs`.
- A `pub` item that no consumer can reach fails the gate.
- Code that reads the environment outside `env.rs` fails the gate.

Harder, and accepted:

- `mod.rs` departs from the Rust Book, which calls `x.rs` beside `x/` the current style, and from the Clinicore API,
  which uses it. The product owner chose `mod.rs` because it keeps each folder whole.
- The test helpers under `crates/kiri/tests/` are `pub(crate)`, because `unreachable_pub` covers test targets too.

## Alternatives considered

- **`x.rs` beside `x/`**: the Rust Book's current style and the Clinicore API's. Rejected by the product owner.
- **Public modules, as before**: the path shows where a type comes from, but the surface spreads over three modules and
  no lint checks it.
- **An architecture test now**, scanning the sources for `reqwest` outside `provider/` and `std::fs` outside
  `home.rs` and `log.rs`: postponed until `sandbox/` exists. The rule that third-party code runs only in a child process
  will then have code to protect, and a test written today would guard almost nothing.
- **Only the minimum**: fixing the cycle and the visibility without splitting files leaves `session.rs` mixing four
  responsibilities.
