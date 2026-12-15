# Kiri — Repository Contract

Layers on the global contract. Product truth: `docs/requirements/`. Architecture decisions:
`docs/decisions/0001-architecture.md`, with its process model replaced by `docs/decisions/0003-in-process-engine.md`
and the crates' inner shape fixed by `docs/decisions/0004-code-structure.md`. Backlog: <https://github.com/users/TheoOdawara/projects/7>, in
one-week sprints.

## Stack

- Rust, in a Cargo workspace (ADR 0001): `crates/kiri-core`, `crates/kiri-tui`, `crates/kiri`.
- Every dependency, the toolchain, the release targets, and what stays in the standard library are in
  `docs/decisions/0002-stack.md`. A dependency not listed there is added to it before the code uses it.

## Programming languages & scripts

- Application code: Rust.
- Repo scripts: Rust, as a `cargo xtask` crate created with the first script. No shell scripts.

## Architecture

Decided in ADR 0001, ADR 0003, and ADR 0004. Built so far: the engine in the interface's process, with `kiri acp` serving ACP on stdio; a text answer streamed from an OpenAI-compatible endpoint; reasoning and tool calls in arrival order, in batches of about 10 ms; the native catalog with request parameters; and every failure reported with its cause. The rest of this section is the target.

- Process model: the TUI, `kiri -p`, and `kiri acp` each run the engine in their own process. There is no
  daemon. A session is saved under `~/.kiri` as it runs and resumes from there; a closed terminal ends the
  running turn. `kiri acp` speaks ACP to the IDE over stdio.
- Crates, with one issue label each:

| Crate | Holds | Depends on | Public surface | Label |
| --- | --- | --- | --- | --- |
| `kiri-core` | Engine and sessions | no other Kiri crate | The `pub use` lines of `lib.rs`: ACP types, `_kiri/*` extension methods, and the engine's entry points | `area:core` |
| `kiri-tui` | Inline interface (full-screen later) | `kiri-core` | `run(engine)` | `area:tui` |
| `kiri` | The binary: CLI, `-p`, `acp`, in one `main.rs` until a second subcommand | `kiri-core`, `kiri-tui` | — | `area:cli` |

- `kiri-core` is split by capability: `protocol`, `agent`, `provider`, `tools`, `permissions`, `sandbox`, `session`,
  `extensions`. Its tree and rules are in `crates/kiri-core/AGENTS.md`.
- Streaming: SSE bytes → provider events → batches of about 10 ms → engine events.
- Claude Pro/Max is an agent backend: the user's installed `claude` CLI in `-p` stream-json mode, its
  built-in tools disabled, Kiri's tools served to it through an MCP server, behind a minimum CLI version.
- A subagent is a child session in the same process.
- Extensions are data (Markdown skills, commands, agents) and child processes (hooks, MCP servers), in
  Claude Code's formats. Third-party code runs only in child processes, and nothing from a plugin or a
  project activates before the user trusts it.
- Persistence is text (JSONL, TOML, Markdown) under `~/.kiri` and `<project>/.kiri`.

## Conventions

- A module with submodules is a folder with `mod.rs`, enforced by `clippy::self_named_module_files`. A `pub` item
  that no other crate can reach fails `unreachable_pub`.
- Only `kiri-core`'s `env.rs` reads the environment, enforced by `disallowed-methods` in `clippy.toml`.
- Versions live in `[workspace.dependencies]`, pinned with `=`; `Cargo.lock` is committed and the gates run
  with `--locked`.
- `kiri-core` errors are `thiserror`, and their `Display` is the user's message, word for word from the spec.
  `kiri` and `kiri-tui` use `anyhow` and print that message.
- Comments:
  - Each module opens with a one-line `//!` saying what it holds.
  - Each item used outside its own module has a one-line `///` saying what it does.
  - A line comment explains only the why of a decision, never what the code does.
  - History, dates, and issue numbers go to `docs/`, never into the code.
  - `// SAFETY:` is required by `clippy::undocumented_unsafe_blocks`, and `shortcut:` marks a known debt.
- `crates/kiri/tests/` runs the real binary against a temporary `HOME` and `USERPROFILE`.

## Branches

- `main`: releases only. Never commit directly.
- `staging`: integration. Every work branch is cut from `staging` and merged into it by PR. The end-to-end
  test of a release runs on `staging` before it merges into `main`.
- Work happens on `feat/…`, `fix/…`, `chore/…` branches. Remote: `origin` (github.com/TheoOdawara/Kiri).
- Neither `main` nor `staging` has GitHub branch protection configured. The rules above are convention
  only.

## Language

English for code, identifiers, file names, comments, docs, `AGENTS.md`, commits, and branches. Interface
text is English until OQ-02 decides on localization.

## Gotchas

- `.claude/settings.json` runs `cargo fmt && cargo clippy --quiet` after every Edit, Write, or MultiEdit,
  on any file, not only `.rs`.
- `kiri` ends its runtime with `shutdown_background`, because tokio's stdin holds a blocking thread that a normal
  drop would wait for.
- A turn updates the conversation and clears `running_turn` before its last event goes out. Otherwise a client's
  immediate next prompt gets "A turn is already running in this session."
- A batch is cleared only after its `send` returns, and a tool call is recorded only after its own. `run_turn`'s
  `select!` can drop the stream mid-send, and `finish` then sends what is still held, without repeating anything.
- `reqwest`'s read timeout restarts when the headers arrive, and SSE comments reset it without reaching
  `eventsource-stream`'s events, so a healthy turn can stay silent past the 60-second idle timeout.

## Project skills

- `gates`: every gate with its exact invocation, and how to serve the docs site. Use before calling work
  done.
