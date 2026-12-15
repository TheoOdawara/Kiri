# Sprint 1 — 2026-11-02 → 2026-11-08

**Goal:** A user opens `kiri`, the daemon starts by itself, a prompt gets an answer streamed inline from an
OpenAI-compatible endpoint, and the user closes the terminal and reattaches to the session.
**Requirements baseline:** v3.1.0, with FR-PRV-10 added to #2 on 2026-11-01
**Items:** #2, #3, #4

## Specs first

None of the three epics has a spec. Each gets `/tightship:spec`, then `/tightship:epic`, before any code:

1. #2, Streamed answers on the daemon
2. #3, Reattach
3. #4, Branded inline interface

The first code task creates the Cargo workspace and CI on Windows, Linux, and macOS.

## Scope

| Epic | In this sprint | Left for a later sprint |
| --- | --- | --- |
| #2 | FR-CNT-02, NFR-SEC-02, FR-AGT-02, FR-PRV-01, FR-PRV-10 | Native catalog entries that need #5's APIs |
| #3 | FR-CNT-01.1, FR-CNT-01.2, FR-CNT-09, NFR-PERF-02 | — |
| #4 | FR-UI-01, FR-UI-06, NFR-PERF-01 | FR-UI-07, NFR-INTR-01, NFR-INTR-02 |

The endpoint's URL, API key, and model come from environment variables, read through the validation file. Setup
inside Kiri belongs to #5 (FR-PRV-09).

## Result — 2026-11-10

| Item | Result |
| --- | --- |
| #2 | Done: merged into `staging` by #20, with tasks #14 to #19. |
| #3 | Not done: spec closed and published as the epic, with tasks #21, #22, and #23. No code. Carried over. |
| #4 | Not done: no spec. Carried over. |

Epic #2 took the whole sprint: it also created the Cargo workspace and CI on three systems. The daemon starts by itself
and streams the answer, so the goal stops short of reattaching, which moves to Sprint 2. No requirement or
architecture change came out of the sprint.
