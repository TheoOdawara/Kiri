# 0003. Process model: the engine runs in each interface's process

- Status: accepted
- Date: 2026-12-14

Supersedes points 1, 2, and 8 of [ADR 0001](0001-architecture.md) and amends [ADR 0002](0002-stack.md).

## Context

ADR 0001 put every session in one daemon per user, so that a turn would outlive a closed terminal and sessions could
talk to each other with no new infrastructure. Building it showed the cost:

- More than a thousand of the 3,100 lines of code served the daemon's lifecycle: the lock, the socket and the named
  pipe, their owner-only access, starting on demand, the idle exit, and a cross-user test harness.
- Nine of the twelve traps recorded in `AGENTS.md` came from that lifecycle.
- Every feature crossed a serialized protocol, even inside one machine.
- Five requirements existed only because of the daemon: FR-CNT-02, FR-CNT-09, FR-TOL-07, NFR-PERF-02, and
  NFR-SEC-02.

Claude Code and Codex CLI run the engine in the interface's process, persist each session, and resume it later. A
closed terminal stops the running turn and keeps the conversation. Of the agents ADR 0001 researched, only Grok Build
and Zero run one daemon per user.

## Decision

### 1. One process per interface

- The inline interface, `kiri -p`, and `kiri acp` each run the engine in their own process. There is no daemon and no
  local socket.
- A session is written under `~/.kiri` as it runs, and the user resumes it later (FR-CNT-03). A closed terminal ends
  the running turn and keeps every message already recorded.
- A process runs with its terminal's environment and working directory. A resumed session takes the environment of
  the terminal that resumed it, and the environment is never stored.

### 2. Boundary — ACP at the IDE, events inside

- `kiri acp` speaks ACP to the IDE over stdio, with the JSON-RPC layer of ADR 0002. Kiri-specific operations stay
  `_kiri/*` extension methods.
- The interactive interface and `kiri -p` call the engine directly and receive the same events, so the engine still
  knows no front-end.

### 3. Subagents and sessions talking to each other

A subagent runs as a child session in the same process. Session-to-session messaging (FR-CNT-08) and subagent attach
(FR-EXT-10) are `Later`; their mechanism is decided by their specs, not here.

## Consequences

Easier:

- One execution path with no lifecycle: no lock, no stale socket, no version mismatch between a client and a daemon.
- No owner-only transport to secure, on any system.
- A test runs the binary and reads its output, with no daemon to wait for.

Harder, and accepted:

- A closed terminal stops the running turn. Running Kiri inside `tmux` keeps it.
- Sessions talking to each other and attaching to a subagent need a mechanism of their own when they are specified.

## Alternatives considered

- **Keep the daemon (ADR 0001)** — keeps a turn running past a closed terminal, at the cost above, for a need resume
  covers in daily use.
- **In-process now, with the daemon kept ready for later** — keeps a serialized boundary inside one process for a
  feature no requirement now asks for.
