# Symbi Shell — Interactive Agent Orchestration

> **Status: Beta.** `symbi shell` is usable day-to-day but the command surface, key bindings, and persistence formats can still change between minor releases. File issues at [thirdkeyai/symbiont](https://github.com/thirdkeyai/symbiont/issues) with the `shell` label.

`symbi shell` is a [ratatui](https://ratatui.rs)-based terminal UI for building, orchestrating, and operating Symbiont agents. It sits on top of the same runtime as `symbi up` and `symbi run`, but exposes it as an interactive session with conversational authoring, live orchestration, and remote attach.

## When to use the shell

| Use case | Command |
|----------|---------|
| Scaffold a project and iterate on agents, tools, and policies with LLM assistance | `symbi shell` |
| Run one agent to completion without an interactive loop | `symbi run <agent> -i <json>` |
| Start the full runtime for webhooks, cron, and chat adapters | `symbi up` |

The shell is the default entry point for authoring. The non-interactive commands are better inside CI, cron jobs, and deployment pipelines.

## Launching

```bash
symbi shell                    # start a fresh session
symbi shell --list-sessions    # show saved sessions and exit
symbi shell --resume <id>      # reopen a session by UUID
```

`--resume` accepts either a UUID or a snapshot name saved previously with `/snapshot`.

## Layout

The [containment operator guide](containment-branch-guide.md#tui-a-separate-complete-review) describes the approval workflow. Local orchestrator and fleet turns require protected audit, and file/command tools use the selected container boundary. Configure explicit workspace mounts as described in [governed shell workspace](shell-containment.md).

The shell uses an inline viewport that shares the terminal with your existing scrollback. You'll see, top to bottom:

- **Project-structure sidebar** (toggleable) — file tree of the current project, highlighting agents, policies, and tools.
- **Trace timeline** — ORGA-phase-coloured cards for Observe, Reason, Gate, and Act, streaming in real time during LLM calls.
- **Agent card** — the currently selected agent's metadata, policies, and recent invocations.
- **Input line** — type `/command` or free-form prose. `@mention` pulls in paths and agents via fuzzy completion.

Syntax highlighting covers the Symbiont DSL, Cedar, and ToolClad manifests via tree-sitter grammars.

Under Zellij, the shell warns that scrollback above the inline viewport may not
render. Use a native terminal or tmux for full fidelity; there is currently no
`--full-screen` flag.

### Key bindings

| Binding | Action |
|---------|--------|
| `Enter` | Submit input (works even when the completion popup is visible) |
| `/` or `@` | Auto-open the completion popup |
| `↑` / `↓` | Navigate input history or popup entries |
| `Ctrl+R` | Reverse history search |
| `Ctrl+G` | Open the Gate panel, including during a busy turn |
| `Tab` | Accept the highlighted completion |
| `Esc` | Close the popup / cancel an in-flight LLM call |
| `Ctrl+L` | Clear the visible output buffer |
| `Ctrl+D` | Exit the shell |

### Reviewing held actions

Open `/gate` or press Ctrl+G. Select with ↑/↓, then press Enter to open the
complete escaped JSON request. Use ↑/↓ or Page Up/Down to inspect long arguments.
Press `a` to approve or `d` to deny that reviewed request. Esc returns to the list,
then closes the panel. Pressing `a` on a list row asks for a review first.

Selection follows the request ID across refreshes. Changes, expiry, removal or a
failed queue read invalidate the review. The panel keeps resolution pending until
it receives the result; a timeout reports an unknown outcome. Connection changes
discard old reviews and wait for any pending resolution. A configured local queue
takes precedence over an attached runtime API. See [approval lifecycle](approval-lifecycle.md).

## Agent orchestration

The orchestrator (ORCH) answers requests in natural language and can delegate
sub-tasks to a fleet of agents. It needs an inference provider key
(`ANTHROPIC_API_KEY`, `OPENAI_API_KEY` or `OPENROUTER_API_KEY`). Without one the
shell starts with ORCH disabled; fleet loading and `/` commands still work.

### Fleet agents

At startup the shell loads agents from `./agents`: TOML manifests with `name`,
`description`, `system_prompt` and an optional `tools` list, and `.symbi` files
parsed with the full DSL grammar. A `.symbi` agent's capabilities map to tools:
`read` grants `read_file` and `search`, `write` grants `edit_file`, and `execute`
grants `shell`. Unknown capabilities grant nothing. Agents that declare behavior
blocks or other requirements conversational execution cannot enforce are refused
with a diagnostic. Supported [inline effect policies](inline-policies.md) restrict
normalized calls before approval.

| Command | What it does |
|---------|-------------|
| `/agents list` | Show the loaded fleet. |
| `/agents load <dir>` | Load additional agents from a directory. |
| `/agents reload` | Re-scan `./agents`, drop invalid or missing definitions and clear cached agent threads. |
| `@<name> <message>` | Talk to one agent in its own multi-turn thread. |
| `/agent use <name>` | Send subsequent plain messages to that agent; the footer shows `→ @<name>`. |
| `/agent clear [name]` | Return to ORCH, or clear the named agent's thread. `/agent use orchestrator` also returns to ORCH. |
| `/agent status` | Show the current addressee. |

Direct messages pass through the same communication policy gate as ORCH
delegation and are audited. Only ORCH can delegate; `delegate` is never granted
to a fleet agent.

### Tools and policy

The governed tools are `read_file` and `search` (read-only), `edit_file` and
`save_artifact` (writes), and `shell`. A fleet agent can call only the tools in
its manifest `tools` list or mapped from its capabilities, and every call by ORCH
or a fleet agent must also be permitted by `policies/shell/orchestrator.cedar`,
which is evaluated deny-by-default. `symbi init` does not create this file. If it
is missing or fails to load, every tool call is denied and the startup notices
say so; ORCH can still converse.

Keep shell grants under `policies/shell/`. The legacy flat
`policies/orchestrator.cedar` is used when the scoped file is absent, but flat
`policies/*.cedar` files are also loaded by `symbi run`, `symbi up` and the HTTP
input server, so a `permit` written there for the shell reaches every surface.

- `edit_file`, `save_artifact` and `shell` calls are held for exact approval in
  the Gate panel (see [reviewing held actions](#reviewing-held-actions)). A held
  action not decided within 120 seconds is denied.
- `shell` is off by default. `--allow-shell` permits it when the policy file has
  loaded and runs each command inside the selected sandbox worker, still with
  approval per call.
- `--yes` (`-y`) skips conversational artifact confirmation only. It never
  approves a write or command.

Paths are relative to `/workspace`. Traversal, symlinks, multiple hard links and
special files are refused, and the host project root is not mounted. See
[governed shell workspace](shell-containment.md) for permissions, limits and
audit.

## Command catalog

Commands are grouped by purpose. Every command accepts `help` / `--help` / `-h` to print a short usage blurb without dispatching to the orchestrator.

### Authoring

| Command | What it does |
|---------|-------------|
| `/init [profile\|description]` | Scaffold a Symbiont project. Known profile names (`minimal`, `assistant`, `dev-agent`, `multi-agent`) run a deterministic scaffold; any other string is treated as a free-form description the orchestrator uses to pick a profile. |
| `/spawn <description>` | Generate a DSL agent from prose. The result is validated against project constraints before being written to `agents/`. |
| `/policy <requirement>` | Generate a Cedar policy for the described requirement and validate it. |
| `/tool <description>` | Generate a ToolClad `.clad.toml` manifest and validate it. |
| `/behavior <description>` | Generate a reusable DSL behavior block and validate it. |

Authoring commands write to disk only after validation passes. Constraint violations are explained in the trace timeline with line-precise errors.

### Orchestration

| Command | Pattern |
|---------|---------|
| `/run <agent> [input]` | Start or re-run an agent. |
| `/ask <agent> <message>` | Send a message to an agent and wait for the reply. |
| `/send <agent> <message>` | Send a message without waiting for the reply. |
| `/chain <a,b,c> <input>` | Pipe the output of each agent into the next. |
| `/parallel <a,b,c> <input>` | Run agents in parallel with the same input; aggregate results. |
| `/race <a,b,c> <input>` | Run in parallel, first successful reply wins, rest are cancelled. |
| `/debate <a,b,c> <topic>` | Structured multi-agent debate on a topic. |

### Operations

| Command | What it does |
|---------|-------------|
| `/agents` | List active agents; see [agent orchestration](#agent-orchestration) for fleet commands. |
| `/monitor [agent]` | Stream live status for the given agent (or all of them). |
| `/logs [agent]` | Show recent logs. |
| `/audit [filter]` | Show recent audit-trail entries; filter by agent, decision, or time range. |
| `/doctor` | Diagnose the local runtime environment. |
| `/memory <agent> [query]` | Query an agent's memory. |
| `/debug <agent>` | Inspect an agent's internal state. |
| `/pause`, `/resume-agent`, `/stop`, `/destroy` | Agent lifecycle controls. |

### Tools and skills

| Command | What it does |
|---------|-------------|
| `/tools [list\|add\|remove]` | Manage ToolClad tools available to agents. |
| `/skills [list\|install\|remove]` | Manage skills available to agents. |

### Scheduling

| Command | What it does |
|---------|-------------|
| `/cron list` | List scheduled agent jobs. |
| `/cron add <description>` | Draft a schedule for review. |
| `/cron pause <job-id>` / `/cron resume <job-id>` | Pause or resume a remote schedule. |
| `/cron run <job-id> [invocation-id]` | Start work, or reuse an explicit ID to check/retry that invocation. |
| `/cron history` | Show recent runs. |

`/cron` requires a remote attach (see below). Trigger results show the invocation
UUID, exact retry command and queued/saved/in-progress/unresolved state. Saved
results include a bounded output preview, reported tokens, available/reserved/
uncertain budget and the protected journal reference. History retains full details. Retain the
UUID: omitting it requests new work. A lost response does not establish failure;
use the displayed retry command or inspect `/cron history <job-id>` after a shell
restart. Unknown effects require reconciliation. See [cron recovery](cron-recovery.md).

### Channels

| Command | What it does |
|---------|-------------|
| `/channels` | List registered channel adapters (Slack, Teams, Mattermost). |
| `/connect <channel>` | Register a new channel adapter. |
| `/disconnect <channel>` | Remove an adapter. |

Channel management requires a remote attach when targeting a deployed runtime.

### Secrets

| Command | What it does |
|---------|-------------|
| `/secrets list\|set\|get\|remove` | Manage secrets in the runtime's encrypted local store. |

Secrets are encrypted at rest with `SYMBIONT_MASTER_KEY` and scoped per agent.

### Deployment (Beta)

> **Status: Beta.** The deploy stack is single-agent in the OSS edition. Multi-agent and managed deploys are on the roadmap.

| Command | Target |
|---------|--------|
| `/deploy local` | Docker with a hardened sandbox runner on the local Docker daemon. |
| `/deploy cloudrun` | Google Cloud Run — builds an image, pushes it, and deploys a service. |
| `/deploy aws` | AWS App Runner. |

`/deploy` reads the active agent and project config and produces a reproducible deployment artifact. For multi-agent topologies, deploy the coordinator and each worker separately and wire them with cross-instance messaging (see [Runtime Architecture](/runtime-architecture#cross-instance-agent-messaging)).

### Remote attach

| Command | What it does |
|---------|-------------|
| `/attach <url>` | Attach this shell to a remote runtime over HTTP or HTTPS. |
| `/detach` | Detach from the currently attached runtime. |

Use `https://` for any remote or production target — the attach channel carries auth tokens and operations traffic, so plaintext HTTP is only appropriate for local development. The `local` shortcut defaults to `http://localhost:8080`, and URLs supplied without an explicit scheme are prefixed with `http://` to preserve the loopback-dev ergonomics; for everything else, pass a full `https://...` URL.

Once attached, `/cron`, `/channels`, `/agents`, `/audit`, and most operations commands act on the remote runtime instead of the local one. `/secrets` remains local — remote secrets stay in the remote runtime's store.

### Session management

| Command | What it does |
|---------|-------------|
| `/snapshot [name]` | Save the current session. |
| `/resume <snapshot>` | Restore a saved snapshot. |
| `/export <path>` | Export the conversation transcript to disk. |
| `/new` | Start a new session, discarding the current one. |
| `/compact [limit]` | Compact the conversation history to fit within a token budget. |
| `/context` | Show the current context window and token usage. |

Sessions are stored under `.symbi/sessions/<uuid>/`. The shell auto-triggers compaction when the context grows past the configured budget.

### Session controls

| Command | What it does |
|---------|-------------|
| `/model [name]` | Show or switch the active inference model. |
| `/cost` | Show token and API-cost totals for the session. |
| `/status` | Show runtime and session status. |
| `/dsl` | Toggle between DSL and orchestrator input modes — DSL mode evaluates in process. |
| `/clear` | Clear the visible output buffer (history is preserved). |
| `/quit` / `/exit` | Exit the shell. |
| `/help` | Show the command catalogue. |

## DSL mode

Press `/dsl` to switch the input line into DSL mode. In DSL mode the shell parses and evaluates input against the in-process DSL interpreter with tree-sitter-backed completion and errors, without routing through the orchestrator. Toggle back with `/dsl` again.

## Constraints and validation

Authoring commands enforce a local validation pipeline:

1. Generated artifacts are parsed against the Symbiont DSL grammar, Cedar, or ToolClad as appropriate.
2. A constraint loader checks the result against project-level constraints (e.g. forbidden capabilities, required policies).
3. Only after both steps succeed is the artifact written to disk.

The orchestrator LLM can see the constraint file's effects through validation errors but cannot modify the file itself — this is the same trust model used by the `symbi tools validate` pipeline.

## Beta caveats

The following parts of the shell are still under active development and may change without a deprecation window:

- `/branch` and `/copy` (session branching) are reserved commands and currently print a "planned for a future release" stub.
- `/deploy cloudrun` and `/deploy aws` are single-agent only.
- Snapshot format and `.symbi/sessions/` layout may change between minor releases; use `/export` if you need durable transcripts.
- Fuzzy-completion heuristics and the trace-timeline layout are tuned based on feedback and may shift.

If you need a stable surface today, prefer `symbi up`, `symbi run`, and the [HTTP API](/api-reference) — those are covered by the compatibility guarantees in `SECURITY.md`.

## See also

- [Getting Started](/getting-started) — installation and `symbi init`
- [DSL Guide](/dsl-guide) — agent definition language reference
- [ToolClad](/toolclad) — declarative tool contracts
- [Scheduling](/scheduling) — cron engine and delivery routing
- [Security Model](/security-model) — trust boundaries and policy enforcement
