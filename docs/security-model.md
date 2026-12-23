# Security Model

How Symbiont contains agent actions, decides which ones may run, and records what
happened.

---

## Overview

This page describes the controls the 3.0 runtime implements. The
[security control catalog](security/README.md) maps each control to its code and
tests and separates implementation from retained validation evidence. The
[containment guide](containment-branch-guide.md) lists which entry points use each
boundary and what each deployment must provide. A control described here applies
only to the paths those pages list.

### Trust assumptions

Runtime and host administrators are trusted. The controls below constrain agents,
model output, tools and the content they read. They do not protect against
someone who can change the runtime binary, its configuration or the host.

### Principles

- **Fail closed:** a missing policy, verifier, approval surface or audit store
  denies the action instead of allowing it.
- **Least privilege:** sandboxes start without network access or host mounts, and
  each tool receives only the files and credentials its invocation is granted.
- **Exact authorization:** policy and approval decisions bind to the prepared call
  that will run, not to a tool name or a description of it.
- **Evidence over claims:** covered runs write a signed, hash-chained journal that
  can be verified after the fact.

---

## Sandboxing

Commands, parsers, MCP stdio servers and managed CLI workers run in a sandbox
chosen by configuration. Select one per agent in the DSL with
`with sandbox = "..." { }`, or set a project default with `[sandbox] tier = "..."`
in `symbiont.toml`. The runtime does not choose a tier by assessing risk.

| Tier | Config name | Boundary | Notes |
|------|-------------|----------|-------|
| Development host | `none` (`tier0`) | None | Needs `SYMBIONT_ALLOW_UNISOLATED=1`; refused in production |
| Landlock | `landlock` | Kernel access control on a native process | Linux only; daemon-free |
| Tier 1 | `docker` (`tier1`) | Container | Default |
| Tier 2 | `gvisor` (`tier2`) | Container on the gVisor user-space kernel | Needs `runsc` |
| Tier 3 | `firecracker` (`tier3`) | KVM microVM | Needs a kernel and rootfs image |
| Hosted | `e2b` | None on this host | Unavailable; see below |

Every on-host tier ships in the open-source runtime. Which ones a host can run
depends on its operating system; see [platform support](getting-started.md#platform-support).

> Strong isolation is a baseline, not an upsell. The tiers stay in the open-source
> runtime so the community can read, audit and reproduce the boundary it depends on.
> Guest attestation is the clearest case: a fingerprint over sources you cannot read
> attests to nothing, so the guest service is open source precisely because it is a
> security control.

### Protected project paths

Every tier refuses a mount or root that would expose the project's own
configuration or audit storage: `symbiont.toml`, `toolclad.toml`,
`mcp-config.toml`, `scope`, `agents`, `tools`, `policies`, `.symbiont` and `.git`.
The check runs against canonical paths in both directions, so mounting a parent
of a protected path is refused too.

### Development host (`none`)

`tier = "none"` runs commands as ordinary host processes. It provides process
lifecycle controls, not containment. It requires `SYMBIONT_ALLOW_UNISOLATED=1`
and is refused whenever `SYMBIONT_ENV=production`, even with that variable set.

<a id="landlock-daemon-free"></a>

### Landlock (native workers)

Named `landlock`, not numbered. This optional Linux backend uses native processes
and an externally managed delegated supervisor. It needs no container image or
container daemon. Docker remains the default. See
[service setup and migration](landlock-supervision.md).

**Configuration:** Select `with sandbox = "landlock"` per agent or set
`[sandbox] tier = "landlock"` in `symbiont.toml`. Registered HTTP and scheduled
agents must select it explicitly; their existing default remains Docker/Tier1.
Read-only and writable ceilings come from `[sandbox.roots]`, shared with the other
backends. `[sandbox.landlock]` carries `abi_floor`, `require_network`, memory, CPU,
PID, lifetime and output limits, plus its `supervisor` configuration.
The default and minimum supported ABI is now 6, even when an older configuration
sets a lower floor. A higher configured floor still applies. Native little-endian
x86_64 or aarch64 and working seccomp filtering are required.

**Use cases:**
- A workstation or desktop where running a container daemon per agent is not
  reasonable
- Confining a local process's filesystem reach, sockets and outgoing signals without
  provisioning an image

**Security features:**
- Filesystem confinement to declared roots, enforced by the kernel
- Landlock ABI-6 scopes prevent signals and abstract Unix socket connections to
  processes outside the worker's domain. Signals within the domain remain usable.
- With the default `require_network = true`, seccomp denies new sockets, covering
  TCP, UDP and pathname Unix sockets. Private Unix **stream** socket pairs remain
  usable. Datagram pairs are denied because they can send to unrelated pathname
  sockets. `io_uring` operations and alternate syscall ABIs are refused so they
  cannot bypass this restriction.
- `require_network = false` explicitly permits new IPv4/IPv6 sockets. It does not
  permit host Unix sockets, other socket families, datagram pairs or `io_uring`.
  This option grants IP network access, including loopback; it is not an egress
  allowlist.
- A base read/execute grant for system executable and library directories, needed
  before any dynamically linked program can start. It carries no writable path,
  nothing under a home directory and no broad `/etc` grant.
- Rulesets demand full enforcement. The crate's default is best-effort, which
  silently ignores what the kernel does not support; that default is not used.
- Rules and the syscall filter are constructed in the parent against open
  filesystem objects. Replacing a root after preparation cannot redirect its
  grant. The child installs the restrictions and marks descriptors above stderr
  close-on-exec using raw syscalls. Missing declared roots fail preparation;
  absent optional system paths may be omitted. Failed installation aborts spawn.
- Extra inherited file, socket and ring descriptors close at exec. Stdin, stdout
  and stderr remain explicit capabilities: SDK callers must supply only intended
  channels. The shipping MCP path uses pipes. This does not revoke capabilities
  an operator deliberately passes through stdio or grants through readable roots.

**Migration.** Hosts with ABI 4 or 5 now fail closed; lowering `abi_floor` cannot
restore the weaker boundary. Workloads requiring Unix services, datagram pairs,
`io_uring` or compatibility executables must use a suitable supervised backend.
Audit descriptors include boundary version 5, shared admission and cgroup supervision, the effective ABI requirement,
signal/socket scopes, socket policy, ring refusal and inherited-descriptor policy.

**Current coverage.** Registered HTTP and scheduled agents, MCP stdio, governed
one-shot commands, Git snapshots, declared-file staging and managed CLI workers
use this backend. Interactive PTYs remain unsupported. Selecting Landlock on an
unsupported path fails rather than switching to unrestricted execution.

**Grant lifetime.** A domain cannot be relaxed once applied. The SDK CLI child
receives its domain once at spawn, including write access to its working
directory. Direct roots authorize the configured hierarchy for that lifetime;
they do not snapshot file contents or restrict writes to new-file publication.
MCP discovery and calls without declared files clear the configured host roots.
Governed MCP and low-level SDK CLI workers retain durable shared CPU/memory/worker
reservations until cgroup removal. Delegated cgroups enforce resource limits and
stop descendants even when they leave the process group. The independent service
manager handles supervisor failure and watchdog expiry. The raw `PreparedDomain`
primitive only applies kernel access controls and does not acquire a lease.

**Fail-closed.** The required Landlock ABI and native architecture are checked
before authorization. Ruleset construction or installation failures, including
unavailable seccomp filtering, abort spawn before the worker executable starts.
There is no partial application or fallback to unrestricted host execution.

**Admission semantics.** `SecurityTier` is a partial order. Landlock satisfies an
explicit Landlock requirement or a no-isolation minimum, but it is incomparable
with hosted execution and the numbered Docker/gVisor/Firecracker ladder. This
prevents a native worker from silently satisfying a container or VM requirement.

**Validation.** `crates/runtime/tests/landlock_sandbox.rs` exercises real restricted
children, including replaced read/write roots and legitimate access through the
original objects, socket and signal restrictions, inherited descriptors, private
stream IPC, explicit IP access and alternate syscall ABI refusal.
`scripts/test-landlock-boundary.py --binary /path/to/symbi
--report /path/to/report.json` exercises shipping signed MCP dispatch, useful
output, filesystem/TCP/UDP/Unix socket and signal denials, required audit and
unsupported-kernel refusal with local synthetic fixtures. Protected observers
independently check for delivered messages and signals. These checks do not
establish adaptive escape resistance. The separate
`scripts/test-landlock-supervision.py` exercises real cgroup lifecycle failures. See the
[kernel's Landlock contract](https://docs.kernel.org/userspace-api/landlock.html).

### Tier 1: Docker

Configure under `[sandbox.docker]` in `symbiont.toml`. The defaults are:

```toml
[sandbox.docker]
image = "python:3.12-slim"
memory_limit = "512m"
cpu_limit = 1.0
pids_limit = 128
network_mode = "none"
user = "65534:65534"
working_dir = "/workspace"
```

The runtime always applies:

- All Linux capabilities dropped, none added back, and `no-new-privileges`
- A non-root numeric user; root and non-numeric users are rejected
- Process, open-file, core-dump and file-size limits
- Private IPC and cgroup namespaces
- Removal of the container after each execution

`network_mode` accepts only `none` or `bridge`. Host and shared namespaces are
refused, and `bridge` is refused in production. Agents that need outbound
requests use governed HTTP tools instead; see
[outbound capabilities](outbound-capabilities.md). `extra_flags` accepts only
`--label=value`. See [Docker containment](docker-containment.md) for the full
contract.

### Tier 2: gVisor

gVisor runs the Docker tier under the `runsc` OCI runtime, which intercepts the
container's system calls in a user-space kernel. The host kernel's attack surface
shrinks accordingly; the Docker hardening above still applies.

```toml
[sandbox.gvisor]
runtime_name = "runsc"   # registered Docker runtime name
runsc_binary = "runsc"   # binary used for the preflight check

[sandbox.gvisor.docker]
# The same keys as [sandbox.docker]
```

**Prerequisites:** Install [`runsc`](https://gvisor.dev/docs/user_guide/install/)
and register it as a Docker runtime in `/etc/docker/daemon.json`. `symbi doctor`
reports whether `runsc` is reachable.

### Tier 3: Firecracker

**Use Cases:**
- Highest-isolation workloads (untrusted code, multi-tenant, regulated data)
- Where syscall-filter granularity (gVisor) is insufficient and a real kernel boundary is required
- Per-execution VM lifecycle for stronger blast-radius containment

**Security Features:**
- Hardware virtualization via KVM
- Per-execution microVM with operator-supplied kernel + rootfs
- Read-only root filesystem; a writable rootfs is rejected
- No shared kernel surface with the host
- **Guest attestation:** the handshake checks the protocol version and a fingerprint
  of the guest service sources, and refuses a stale or mismatched image before any
  command is sent
- **Independent VMM ownership:** a supervisor outside the reasoning loop owns VM
  lifetime, so a VM cannot outlive its supervisor, and an orphaned VM is reclaimed
  against a verified process identity rather than a reusable PID
- **Unprivileged guest workload:** commands run as a non-root guest user with
  `no_new_privs` and explicit process and file-descriptor limits

**Configuration:** `[sandbox.firecracker]` in `symbiont.toml`:

```toml
[sandbox]
tier = "tier3"

[sandbox.firecracker]
kernel_image_path = "/var/lib/firecracker/vmlinux"
rootfs_path       = "/var/lib/firecracker/rootfs.ext4"
vcpus             = 1
mem_mib           = 512
rootfs_read_only  = true
```

**Prerequisites:** Operator must supply (a) a Firecracker-compatible kernel image and (b) a root filesystem image with the matching compiled guest service. **See [`docs/firecracker-setup.md`](firecracker-setup.md) for a step-by-step quickstart, the in-VM init contract, and a hardening checklist.** `symbi doctor` reports whether the `firecracker` binary is reachable.

Once you have both artifacts, scaffold a tier3 project with:

```bash
symbi init --profile assistant --sandbox tier3 \
  --firecracker-kernel /var/lib/firecracker/vmlinux \
  --firecracker-rootfs /var/lib/firecracker/rootfs.ext4
```

`symbi init` validates that both files exist before writing `symbiont.toml`, so misconfigurations surface at scaffold time rather than first agent run.

### Hosted execution: E2B

The DSL and configuration accept `e2b`, but governed execution rejects it with
"hosted command transport is unavailable". There is no fallback to the host. In
the admission order, hosted execution satisfies neither a host-isolation nor a
Landlock requirement (`SecurityTier::satisfies`).

---

## Policy Enforcement

Every action the reasoning loop proposes passes a policy gate before it runs.
Inline DSL policies, Cedar policies and any required human approval must all
permit an effect.

### Fail-closed default

The reasoning loop is **fail-closed** by default. With no policy backend
configured, `DefaultPolicyGate::new()` denies every `ToolCall` and `Delegate`
action with the reason `"No policy gate configured (DefaultPolicyGate::new is
fail-closed; wire OpaPolicyGateBridge or pass --insecure-allow-all)"`. `Respond`
actions remain allowed so the agent can still answer in text.

For local development only, permissive mode allows every action:

- `symbi up --insecure-allow-all`, or
- `SYMBI_INSECURE_ALLOW_ALL=1` for `symbi up` and `symbi run`.

The runtime prints a warning banner at startup and logs every action evaluated in
this mode. [Governed improvement](governed-improvements.md) runs refuse it.

<a id="cedar-policy-engine"></a>

### Cedar policies

[Cedar](https://www.cedarpolicy.com/) is the default policy backend and is
included in every published binary. `symbi up` and `symbi run` load
`policies/*.cedar` at startup into a deny-by-default `CedarPolicyGate`. With no
policy files present, they fall back to the fail-closed default above.

Requests use these names:

| Element | Form |
|---------|------|
| Principal | `Agent::"<agent-id>"` (the agent's UUID) |
| Text response | `Action::"respond"` |
| Tool call | `Action::"tool_call::<tool-name>"` |
| Delegation | `Action::"delegate::<target-agent>"` |

For example, to stop every agent from delegating to `billing`:

```cedar
forbid(
    principal,
    action == Action::"delegate::billing",
    resource
);
```

Test a decision without running an agent with `symbi policy evaluate`, which
reads a tool-call event and reports allow or deny for a policy directory.
Library users can drop Cedar from `symbi-runtime` with
`--no-default-features`; the `symbi` binary always includes it.

SDK users can wire `CedarPolicyGate` directly:

```rust
use symbi_runtime::reasoning::cedar_gate::CedarPolicyGate;

// Create a Cedar policy gate with deny-by-default stance
let cedar_gate = CedarPolicyGate::deny_by_default();
let agent_id = symbi_runtime::types::AgentId::new();
let (journal, audit) = symbi_runtime::reasoning::run_audit::open_run_journal(
    trusted_project, agent_id,
).await?;
println!("Audit: {}", serde_json::to_string(&audit)?);
let runner = ReasoningLoopRunner::builder()
    .provider(provider)
    .executor(executor)
    .policy_gate(Arc::new(cedar_gate))
    .journal(journal)
    .build();
```

### Per-surface policy scoping

Entry points do not share a threat model: `symbi run` and the HTTP input server
dispatch real tool calls, `symbi shell` has its own file-editing tools, and the
`symbi up` chat coordinator runs no tools at all. Policies are therefore layered:

- `policies/*.cedar`: **shared**, loaded by every surface's gate.
- `policies/<surface>/*.cedar`: loaded **only** by the surface it names.

The surface names are `run`, `coordinator`, `http-input`, `managed-cli`, `eval`,
`shell`, `scheduler` and `mcp-server`. `symbi up` builds one gate per surface, so
a grant for unattended webhook agents does not reach the operator chat path.
They share one escalation queue, so held actions reach the same approvers.

Reserve the flat directory for rules that apply everywhere, and put anything
tool-specific under its surface. Mode B reads `policies/managed-cli/`, not
`policies/run/`: a policy in the wrong directory loads nowhere and looks the same
as no policy. When a gate falls through to fail-closed, the log names both
directories it searched.

### Inline effect policies

Agent definitions can carry `policy` blocks that restrict effects independently
of Cedar. The runtime enforces a fixed subset: `allow` and `deny` rules whose
selectors are literal strings, string arrays or booleans. Unsupported rules,
including `require:` and `audit:`, fail the invocation before any provider call.

```symbi
policy shared {
    deny: ["shell", "delegate::untrusted"]
}
```

See [inline effect policies](inline-policies.md) for the supported rules and the
entry points that enforce them.

### OPA backend transport

When using `OpaPolicyGateBridge` with `SYMBIONT_OPA_URL`, the client **refuses
plaintext HTTP to a non-loopback host** and fails closed (denies), because an
on-path attacker could otherwise spoof an `allow` decision. Plaintext is
permitted only for loopback (a local OPA sidecar) or when
`SYMBIONT_OPA_ALLOW_INSECURE=1` is set (local testing only). Set
`SYMBIONT_OPA_AUTH_TOKEN` to send a bearer token with each authorization query.
Use `https://` for any remote OPA endpoint.

### Inter-agent communication

`CommunicationPolicyGate` evaluates every `ask`, `delegate`, `send_to`,
`parallel` and `race` call before it runs.

- **Conditions:** `SenderIs(agent)`, `RecipientIs(agent)`, `Always`, and composite
  `All`/`Any`
- **Effects:** `Allow` or `Deny { reason }`
- **Priority:** rules are evaluated highest-priority first; the first match wins
- **Default:** deny. Only the development REPL server opts into a permissive gate.

A denial is returned to the calling agent as an error it can reason about.

Messages on the local bus are signed with Ed25519, using one key per bus
instance. They are **not encrypted**: the payload travels in plaintext inside the
process. Remote bus messages carry AgentPin JWTs to identify the sending agent.

---

## Human Approval

Some calls must not run until a person approves that exact call. A call needs
approval when its ToolClad manifest requires human approval, or when its tool name
is listed in `SYMBIONT_REQUIRE_APPROVAL_TOOLS` (comma-separated, read by
`symbi up`).

1. The gate holds the call in the shared escalation queue with one deadline.
2. An approval surface shows the complete request. An expired request cannot
   be approved and permits no effect.
3. Approval issues an exact, single-use receipt bound to the prepared call,
   principal, session and trusted context. Policy evaluation, the receipt check
   and the required pre-effect audit record still run before dispatch.

The approval surfaces are:

- `symbi run --approval-terminal [--approval-timeout SECONDS]`, which reads the
  answer from the controlling terminal, never from a pipe or a worker's stdin
- The Gate panel in `symbi-shell` (Ctrl+G)
- The runtime's authenticated approval API

Without one, approval-required calls fail closed. The audit record names the
approver as the local runtime operator's OS account; it does not verify an
individual. See [approval lifecycle](approval-lifecycle.md) and
[prepared calls](prepared-calls.md).

The separate `symbi-approval-relay` crate is a standalone library that races a
terminal prompt against Slack and accepts whichever answers first. It redacts
arguments and keeps a plain log. The runtime does not use it, and it adds no
second-channel check.

---

## Audit

### Protected run journal

Ordinary and managed `symbi run`, HTTP reasoning requests, scheduled ORGA runs,
the MCP `invoke_agent` route, coordinator chat and chat-platform responses write a
protected journal under `.symbiont/governed/`. Each record is signed with Ed25519,
durably appended and hash-chained, and records bound to an invocation carry its
run ID. The CLI prints the run ID, journal path and public key before inference.
If the journal cannot be opened or a required record cannot be written, the run
stops before further effects.

Verify a run later with the public key and run ID you kept:

```bash
symbi audit inspect .symbiont/governed/<journal> --public-key <HEX> --run-id <UUID>
```

It reports incomplete or unknown outcomes without replaying any work. Protected
journals currently require Unix. See [run audit](run-audit.md) for the format,
key custody and coverage limits.

The SDK's `ReasoningLoopRunner::builder()` requires an explicit journal.
`BufferedJournal` is for tests and display only and provides no durability.

### Other signed records

- The critic audit chain (`reasoning/critic_audit.rs`) is a signed, hash-chained
  library type that shipped entry points do not use.
- Session transcripts are signed and hash-chained but need the off-by-default
  `session` feature.

---

## Runtime API Authentication

`symbi up --api-keys-file PATH` protects `/api/v1/*` with a key store. Create keys
with `symbi api-key create KEY_ID --file PATH`. The command prints the key once,
and only its Argon2 hash is written to the file, a JSON store kept at mode `0600`. The
legacy single `SYMBIONT_API_TOKEN` still works but is deprecated and logs a
warning.

---

## Tool Security

Symbiont provides two complementary layers for tool security:

- **SchemaPin**: cryptographic verification of MCP tool schemas (identity and integrity)
- **[ToolClad](toolclad.md)**: declarative tool contracts with argument validation, scope enforcement, injection prevention, and Cedar policy generation

ToolClad governs *how* tools execute (input validation, scope boundaries, evidence capture). SchemaPin governs *whether* to trust a tool's identity (signature verification, key pinning).

### SchemaPin verification

```mermaid
sequenceDiagram
    participant Tool as Tool Provider
    participant SP as SchemaPin
    participant Runtime as Symbiont Runtime
    participant Agent as Agent

    Tool->>Tool: Sign schema with provider private key
    Tool->>SP: Publish signed schema + public key

    Agent->>Runtime: Request Tool Use
    Runtime->>SP: Verify schema signature against pinned key
    SP-->>Runtime: Verification Result (valid / invalid / unknown key)
    Runtime-->>Agent: Allow/Deny Tool Use
```

MCP schema verification is **enforced by default**
(`enforce_mcp_verification = true`), including the SDK's `call_tool`. A missing
key or unsigned schema blocks invocation. A server entry can provision its key
with `public_key_pem`; otherwise the key is pinned in the local key store on first
use (TOFU). Local development can opt out with
`ToolCladExecutor::with_mcp_verification(false)`; production rejects the opt-out.
See [MCP tools](mcp-tools.md#verification-and-local-development).

Verification is purely cryptographic. It does not review what a tool does.

Separately, `symbi schemapin pin` and `symbi schemapin verify` pin and check the
hash of each MCP server's entry in `.mcp.json`, for use in session-start hooks.

### Governed Blob broker

The [Blob](mcp-tools.md#blob-task-handoffs) integration exposes only Blob's five
storage tools through a runtime-owned connection to a local daemon. The runtime
fixes the endpoint and scoped token before Cedar authorization and verifies Blob's
SchemaPin signature; this verification cannot be disabled. No daemon credential,
locker mount or host process reaches a sandbox worker. Stored content remains
untrusted input.

### Outbound HTTP

Governed HTTP tools reach the network only through operator-owned
[outbound capabilities](outbound-capabilities.md), which bind each tool to a named
operation, destination, credential source and lifetime.

---

## ClawHavoc Skill Scanner

The ClawHavoc scanner provides content-level defense for agent skills. Recognized text files are scanned before loading. Critical or High findings fail the scan. Discovery/read failures, links, special files, and limit violations also fail the scan; a partial scan is never reported as clean.

Content scanning is enabled by default and optional through `SkillsConfig::scan_enabled`.
Library callers must enforce the scan and signature statuses in `LoadedSkill`.
Verification applies to the captured bundle; it does not make later reads or
execution from the original directory immutable.

### Confined reads and signature verification

Skill loading and scanning retain directory handles and refuse links inside the
bundle. The loader scans the captured instruction text it returns, so replacing
`SKILL.md` after reading it cannot substitute unscanned instructions. Symlinked
skill roots are refused; trusted parent-path aliases are resolved at selection.

Signature verification first creates a private snapshot limited to 1,000 files,
20 directory levels, 16 MiB per file and 64 MiB total. This includes binary assets
and the signature file. Oversized or linked bundles are rejected before
cryptographic verification. Signatures now use the `symbi-skill-v2` envelope;
legacy root-only signatures are refused and must be re-signed with
`symbi skills sign DIR --key KEY.pem --domain publisher.example`.

`verify_skill_with_discovery(path, discovery, expected_domain)` requires an explicit
trusted DNS authority and a discovery document obtained through that authority.
It checks the signature's claimed domain and derives the name, content hash,
manifest and key identifier from captured content and the trusted key. The
signed envelope binds the format, normalized domain, name, key identifier,
signing timestamp and full ordered manifest. Each manifest entry hashes file
content separately from its path, preventing ambiguous path/content boundaries.
The timestamp is a publisher claim, not trusted time evidence. Cached pins identify keys; they do
not verify current content. Loaders without a discovery document report signed
content as unverified. `symbi skills verify` exits nonzero on all verification or
discovery failures, and `symbi skills scan` exits nonzero on incomplete scans.

The envelope is a compact UTF-8 JSON array in this order: format, domain, name,
key identifier, timestamp, and a lexicographically ordered object mapping
portable slash-separated UTF-8 paths to `sha256:HEX` content digests. Only the
root `.schemapin.sig` file is excluded. The payload is signed with ECDSA P-256
and SHA-256; `.schemapin.sig` retains the metadata field names, with
`schemapin_version = "symbi-skill-v2"` and `skill_hash = SHA256(payload)`.
Consumers must support this format; legacy SchemaPin skill verifiers cannot
verify it. Tool-schema signatures and discovery documents retain their existing
protocols. `scripts/resign_skill.sh` requires the updated executable and checks
the publisher identity before replacing the published signature.

### Severity Model

| Level | Action | Description |
|-------|--------|-------------|
| **Critical** | Fail scan | Active exploitation patterns (reverse shells, code injection) |
| **High** | Fail scan | Credential theft, privilege escalation, process injection |
| **Medium** | Warn | Suspicious but potentially legitimate (downloaders, symlinks) |
| **Warning** | Warn | Low-risk indicators (env file references, chmod) |
| **Info** | Log | Informational findings |

### Detection Categories (40 Rules)

**Original Defense Rules (10)**
- `pipe-to-shell`, `wget-pipe-to-shell` — Remote code execution via piped downloads
- `eval-with-fetch`, `fetch-with-eval` — Code injection via eval + network
- `base64-decode-exec` — Obfuscated execution via base64 decoding
- `soul-md-modification`, `memory-md-modification` — Identity tampering
- `rm-rf-pattern` — Destructive filesystem operations
- `env-file-reference`, `chmod-777` — Sensitive file access, world-writable permissions

**Reverse Shells (7)** — Critical severity
- `reverse-shell-bash`, `reverse-shell-nc`, `reverse-shell-ncat`, `reverse-shell-mkfifo`, `reverse-shell-python`, `reverse-shell-perl`, `reverse-shell-ruby`

**Credential Harvesting (6)** — High severity
- `credential-ssh-keys`, `credential-aws`, `credential-cloud-config`, `credential-browser-cookies`, `credential-keychain`, `credential-etc-shadow`

**Network Exfiltration (3)** — High severity
- `exfil-dns-tunnel`, `exfil-dev-tcp`, `exfil-nc-outbound`

**Process Injection (4)** — Critical severity
- `injection-ptrace`, `injection-ld-preload`, `injection-proc-mem`, `injection-gdb-attach`

**Privilege Escalation (5)** — High severity
- `privesc-sudo`, `privesc-setuid`, `privesc-setcap`, `privesc-chown-root`, `privesc-nsenter`

**Symlink / Path Traversal (2)** — Medium severity
- `symlink-escape`, `path-traversal-deep`

**Downloader Chains (3)** — Medium severity
- `downloader-curl-save`, `downloader-wget-save`, `downloader-chmod-exec`

### Executable Whitelisting

`AllowedExecutablesOnly` checks recognized shebang interpreters. It does not
parse arbitrary commands or restrict what a worker can execute. Runtime sandbox
and tool policies remain independent controls. Multiple allowlists in one scanner
configuration are rejected rather than silently overriding one another.

### Custom Rules and Scan Identity

`DenyContentPattern` and `DenyFileReference` produce blocking High findings;
`DenyShellPattern` produces Critical findings. Existing `custom_deny_patterns`
configuration now blocks matching content. Use `WarnContentPattern` explicitly
when only an advisory finding is intended:

```rust
use symbi_runtime::skills::{ScanRule, SkillScanner};

let scanner = SkillScanner::try_with_custom_rules(vec![
    ScanRule::DenyContentPattern(r"internal\.corp\.example\.com".into()),
    ScanRule::WarnContentPattern(r"review-needed".into()),
])?;
# Ok::<(), symbi_runtime::skills::ScanRuleError>(())
```

Fallible constructors return `ScanRuleError` on invalid regexes. The existing
`with_custom_rules` constructor remains available, but an invalid configuration
makes every scan fail with `scan-configuration-invalid`; it never silently uses
a partial ruleset. Custom rule IDs hash the pattern instead of echoing it in
reports. This changes the previous pattern-containing custom IDs.

Every `ScanResult`, including failed/incomplete scans, carries `identity`:
`engine_version`, `semantics_version`, `ruleset_version`, and `policy_sha256`.
The policy digest binds the ordered built-in definitions, ordered custom rules,
matching/verdict semantics, ruleset revision and scan limits. It identifies the
requested policy even when validation fails; it is not a signature. Engine
version is the runtime package version and is reported separately.

```sh
symbi skills scan ./my-skill --json
symbi skills scan ./my-skill --deny-pattern 'internal\.corp\.example\.com' --json
symbi skills scan ./my-skill --warn-pattern 'review-needed'
```

`--json` emits one JSON result without progress output. A blocking finding,
invalid rule or incomplete scan exits 1; a clean or advisory-only scan exits 0.
The SDK loader returns the scan result alongside loaded content; callers must
honor its verdict. Content scanning remains optional via `scan_enabled`.

See [ClawHavoc rule maintenance](clawhavoc-rule-maintenance.md) for the corpus,
versioning contract and source provenance. The opt-in [signed rule updater](clawhavoc-updates.md)
adds independently verified packs selected through `--rules-dir` or
`SkillsConfig.rule_pack_dir`. Invalid or expired selected packs fail scans;
the built-in rules always remain active.

---

## Invisible-Character Sanitization (`symbi-invis-strip`)

`symbi-invis-strip` is a zero-dependency crate that strips characters which
render as nothing but change meaning, a common carrier for prompt injection.

### What it removes

- ASCII C0 (0x00–0x1F) and DEL (0x7F), except for `\t` `\n` `\r`
- ASCII C1 (0x80–0x9F)
- Zero-width characters (ZWSP, ZWNJ, ZWJ)
- Bidirectional overrides (LRO, RLO, PDF, LRE, RLE, LRI, RLI, FSI, PDI)
- Word joiner and the invisible-operator block
- Byte-order marks (BOM)
- Variation selectors (VS1–VS16 and supplementary VS17–VS256)
- Characters in the Unicode Tag block (U+E0000–U+E007F)

### Where it runs

The runtime calls it in one place: values of the ToolClad `agent_summary`
argument type. It is a best-effort cleanup there, not a load-bearing control.
Chat input, webhook payloads, other tool arguments and skill content are not
stripped; rely on policy, argument validation and the skill scanner for those.

The opt-in `sanitize_field_with_markup` variant also removes `<!-- ... -->` HTML
comments and fenced code blocks. Use it only for fields where hidden markup has
no legitimate use.

---

## Cedar Policy Linter

`.github/scripts/lint-cedar-policies.py` checks `.cedar` files for policies that
*look* correct but contain characters that change the decision.

- **Homoglyphs** in action and principal literals, such as Cyrillic `а` (U+0430)
  in place of Latin `a`. Resource names are not checked.
- **Invisible control characters** inside identifiers, string literals or between
  tokens.

The `test` CI workflow runs it on every change. `scripts/pre-commit` runs the
same check locally once you install it as a Git hook.

---

## Network Controls

- **Sandboxes:** Docker and gVisor start with `network_mode = "none"`; Landlock
  denies new sockets by default (`require_network = true`). Production refuses
  Docker bridge networking and Landlock `require_network = false`.
- **Outbound requests** go through governed HTTP tools and
  [outbound capabilities](outbound-capabilities.md).
- **SSRF guard:** URLs from users or manifests are checked by `net_guard`, which
  rejects non-HTTP schemes, loopback, private, link-local and cloud-metadata
  addresses. The check is lexical; it does not resolve DNS, so it does not stop
  DNS rebinding.
- **TLS:** the runtime API serves plain HTTP. Terminate TLS in a reverse proxy in
  front of `symbi up`. The OPA client refuses remote plaintext, as described
  above.

---

## Cryptography

| Use | Algorithm |
|-----|-----------|
| Protected run journals | Ed25519 signatures over a SHA-256 hash chain |
| Local inter-agent messages | Ed25519 signatures, one key per bus; not encrypted |
| Skill signatures, SchemaPin, AgentPin | ECDSA P-256 with SHA-256 (ES256) |
| API keys at rest | Argon2 hashes |
| Release artifacts | Sigstore cosign keyless signatures; see [release verification](release-verification.md) |

Runtime keys come from an environment variable, a file or the OS keychain.
Secrets can also come from HashiCorp Vault or OpenBao. The `fips` feature routes
cryptographic operations through `aws-lc-rs` in FIPS mode.

---

## Deployment

### Production mode

Set `SYMBIONT_ENV=production` for production deployments. Unknown values are
refused rather than treated as development. Production mode refuses, among other
things:

- Development host (`none`) execution
- Docker bridge networking and Landlock `require_network = false`
- Disabling MCP schema verification

### Environment variables

| Variable | Effect |
|----------|--------|
| `SYMBIONT_ENV` | `production`/`prod`, `staging`, `development` (default) or `test` |
| `SYMBIONT_ALLOW_UNISOLATED` | `1` permits the `none` tier outside production |
| `SYMBI_INSECURE_ALLOW_ALL` | `1` enables permissive policy mode (development only) |
| `SYMBIONT_REQUIRE_APPROVAL_TOOLS` | Comma-separated tool names that need human approval in `symbi up` |
| `SYMBIONT_OPA_URL`, `SYMBIONT_OPA_AUTH_TOKEN`, `SYMBIONT_OPA_ALLOW_INSECURE` | OPA backend location, bearer token and loopback-only plaintext override |
| `SYMBIONT_SANDBOX_SUPERVISOR`, `SYMBIONT_SANDBOX_STATE_DIR` | Sandbox supervisor binary and shared state directory |
| `SYMBIONT_API_TOKEN` | Legacy runtime API token; deprecated in favor of `--api-keys-file` |

### Container image

The published image is based on `debian:bookworm-slim`, installs
`/usr/local/bin/symbi` and runs as the unprivileged `symbi` user. See
[Docker](docker.md) for tags and compose examples.

---

## Vulnerability Reporting and Support

Report vulnerabilities privately to security@thirdkey.ai, not in a public issue.
3.0.x receives security fixes. 2.0.x receives critical fixes to Symbiont's own code
until 2027-01-31. See
[SECURITY.md](https://github.com/ThirdKeyAI/Symbiont/blob/main/SECURITY.md) for
response times and the disclosure policy, and
[release verification](release-verification.md) to check a binary's provenance.

---

## Not Implemented

The runtime does **not** currently provide:

- HSM-backed keys, key rotation or encrypted inter-agent messages
- TLS termination, mutual TLS or certificate pinning in the runtime API
- Automated incident detection, classification or response
- AI review of tool behavior before use
- Post-quantum cryptography

---

## Next Steps

- **[Security controls and evidence](security/README.md)**: the control catalog
- **[Containment guide](containment-branch-guide.md)**: which paths each boundary covers
- **[Runtime architecture](runtime-architecture.md)**: how the components fit together
- **[Contributing](contributing.md)**: security development guidelines
