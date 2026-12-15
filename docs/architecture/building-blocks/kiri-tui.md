# kiri-tui

The interactive interface: inline in Milestone 1, full-screen later. It runs turns through `kiri-core`'s
`Engine` and `Session` and draws their events. It exposes only `run(engine)`. Milestone: M1.

## What it never does

- It never calls a provider, runs a tool, or touches a file of the project: the engine does.
- It never decides a permission; it shows the request and returns the user's answer.

## What it carries

| Concern | Requirements | Milestone |
| --- | --- | --- |
| Line client, until the inline interface replaces it in #4 | [FR-AGT-02](../../requirements/functional/agent.md#fr-agt-02) | M1 |
| Inline interface on the native scrollback | [FR-UI-01](../../requirements/functional/interfaces.md#fr-ui-01) | M1 |
| Seal, tagline, and palette | [FR-UI-06, 07](../../requirements/functional/interfaces.md#fr-ui-06) | M1 |
| Live input while streaming | [NFR-PERF-01](../../requirements/non-functional/performance.md#nfr-perf-01) | M1 |
| Truecolor fallback and `NO_COLOR` | [NFR-INTR-01, 02](../../requirements/non-functional/interaction.md) | M1 |
| Full-screen interface and the choice between the two | [FR-UI-02, 03](../../requirements/functional/interfaces.md#fr-ui-02) | Later |

Its inner blocks are not decided; the interface's spec decides them.
