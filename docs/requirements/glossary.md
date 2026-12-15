# Glossary

| Term | Meaning |
| --- | --- |
| ACP | Agent Client Protocol: the JSON-RPC protocol between an IDE and `kiri acp`. |
| Agent backend | A provider whose own loop drives the turn while Kiri executes the tools; today only the Claude subscription. |
| Approval mode | Plan, default, or auto: how much the agent does without asking. |
| Bundled skill | A skill shipped inside Kiri. |
| Catalog | The table in the Kiri binary of well-known models and their reasoning settings. |
| Checkpoint | A point of the conversation the agent's file edits can be rolled back to. |
| Classifier | An optional model that judges each action in auto mode. |
| Command | A Markdown file the user invokes by name. |
| Gate | The repository's own checks, run before the agent may declare work finished. |
| Hook | A user script run as a child process on an agent event. |
| Interface | A way to run Kiri: the inline or full-screen interface, `kiri -p`, or `kiri acp`. |
| Marketplace | A git repository listing plugins. |
| MCP | Model Context Protocol: a server process whose tools the agent can call. |
| Permission | A rule that makes an action run, ask, or be blocked. |
| Plugin | A bundle of skills, commands, agents, hooks, and MCP servers. |
| Provider | A source of model output: an API, a local server, or a subscription. |
| Running session | A session whose turn is in progress or waiting for an approval. |
| Sandbox | OS-level confinement of the commands the agent runs. |
| Session | One conversation with its history and state, saved under `~/.kiri` so the user can resume it. |
| Side effect | Any change outside the conversation: a file write, or a command that changes state. |
| Skill | A Markdown file of reusable instructions. |
| Subagent | A child session the agent dispatches for a scoped task. |
| Trust | The user's explicit approval for a project or plugin to take effect. |
| Turn | One prompt and everything the agent does until it answers. |
| Vim editing | Modal editing of the prompt: normal mode moves and edits, insert mode types; unrelated to approval modes. |
