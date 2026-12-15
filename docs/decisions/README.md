# Decisions

Each ADR records why a cross-cutting choice was made. The current map is in
[architecture/](../architecture/README.md).

| ADR | Decides | Status |
| --- | --- | --- |
| [0001](0001-architecture.md) | Architecture: the daemon, the ACP boundary, three crates, modules by capability, extensions as data | accepted, amended 2026-10-27; points 1, 2, and 8 superseded by 0003 |
| [0002](0002-stack.md) | Stack: every dependency, the toolchain and release targets, and what stays in the standard library | accepted, amended 2026-12-14 |
| [0003](0003-in-process-engine.md) | Process model: the engine runs in each interface's process, and sessions resume from disk | accepted |
