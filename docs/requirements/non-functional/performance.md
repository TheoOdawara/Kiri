# Performance efficiency — `PERF`

ISO/IEC 25010 characteristic: performance efficiency.

## NFR-PERF-01 — Live input {#nfr-perf-01}

The system shall keep input live while the model streams or a tool runs.

| Attribute | Value |
| --- | --- |
| Rationale | The interface never blocks on the network or a tool. |
| Source | Author interview, 2026-09-30 |
| Priority | Must |
| Status | approved |
| Milestone | M1 |
| Since | v1.0.0 |

**Acceptance criteria:**

- **NFR-PERF-01.1** — While the model streams or a tool runs, a keystroke is drawn within 50 ms at the 95th percentile.

## NFR-PERF-02 — Daemon idle exit {#nfr-perf-02}

The system shall stop the daemon after an idle period with no running session and no connected client.

| Attribute | Value |
| --- | --- |
| Rationale | No process outlives its use. |
| Source | [ADR 0001](../../decisions/0001-architecture.md) |
| Priority | Won't (this release) |
| Status | retired |
| Milestone | Later |
| Since | v1.0.0 |
| Retired | v4.0.0: there is no daemon ([ADR 0003](../../decisions/0003-in-process-engine.md)) (2026-12-14) |

**Acceptance criteria:**

- **NFR-PERF-02.1** — Given no running session and no connected client, when 10 minutes pass, then the daemon has exited.
