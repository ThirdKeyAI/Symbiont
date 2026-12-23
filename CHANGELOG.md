# Changelog

All notable changes to the Symbiont project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Security

- Opt-in signed ClawHavoc feeds add reviewed rules using independently pinned
  P-256 keys, bounded HTTPS downloads, whole-pack validation, monotonic versions,
  expiry checks and atomic activation retaining the previous verified pack.
  `skills rules init/update/status/sign` manages feeds and publisher artifacts;
  `skills scan --rules-dir` and `SkillsConfig.rule_pack_dir` select installed rules.
  No default feed or production signing key is shipped.
- ClawHavoc custom content/file denies now block rather than warn. Invalid rule
  configurations fail closed, and fallible constructors expose validation errors.
  `WarnContentPattern` provides an explicit advisory alternative. Custom finding
  IDs now contain pattern digests rather than the patterns themselves.
- The setuid/setgid rule distinguishes special permission bits from ordinary
  three-digit modes; `chmod 600` and removing setuid no longer trigger it.
- Skill scan results identify the engine, semantics, bundled ruleset and complete
  policy digest. `symbi skills scan` supports `--json`, `--deny-pattern` and
  `--warn-pattern`; a regression corpus covers blocking and legitimate controls.

## [3.0.2] - 2026-12-21

### Added

- Governed Blob handoffs. A `[servers.blob.blob]` entry in `mcp-config.toml`
  sends Blob's five storage tools through a runtime-owned connection to a
  same-user local Blob daemon instead of spawning `blob mcp`. The runtime
  checks the daemon's owner, reads the scoped token (`env.BLOB_TOKEN`,
  `token_env` or `token_file`) before Cedar authorization, always verifies the
  SchemaPin signature, and records the run UUID in checkpoints. Workers get no
  socket, mount or token. Requires Blob 0.2.0 or later (`blob connect
  symbiont`); see `docs/mcp-tools.md`.
- ToolClad `array` and `object` argument types (JSON, at most 32 KiB).
  MCP-backed tools now pass integers, numbers, booleans, arrays and objects
  with their JSON type, and leave out optional arguments that were not
  supplied instead of sending empty strings.
- `symbi run --model <MODEL>` selects the model for one run's inference calls,
  for example `--model claude-haiku-5-5`. `LoopConfig` has a matching optional
  `model` field, and the run journal's start record includes it. Bedrock runs
  now honor a per-run model as well. Managed CLI agents refuse the flag.

### Fixed

- `symbi run` failed with a 400 on every current Claude model, because the
  reasoning loop always sent its 0.3 default temperature. Claude models after
  Opus 4.6 no longer receive a temperature, on the Anthropic API or on Bedrock.
  The same applies to OpenAI's GPT-5 and later on Bedrock and on the OpenAI
  API, which now also receive `max_completion_tokens` instead of `max_tokens`.
  OpenRouter and local OpenAI-compatible endpoints are unchanged.

### Changed

- `RmcpStdioClient::list_tools` returns `rmcp` 3 `Tool` values (`rmcp` moved
  from 2.2 to 3.15).
- Support for the 2.0.x line ends 2027-01-31. Until then 2.0 receives only
  critical fixes to Symbiont's own code; its dependency advisories are fixed
  only in 3.0.x. See `SECURITY.md`.

### Security

- Dependency upgrades clear the five advisories 3.0.1 listed as known: `rmcp`
  3.15 (RUSTSEC-2026-0457, -0462), `ed25519-dalek` 3 with `curve25519-dalek`
  5.1 (RUSTSEC-2026-0620), `rusqlite` 0.44 with its bundled SQLite
  (RUSTSEC-2026-0459), and `agentpin` 0.3.1 and `schemapin` 1.3.1 on `p256`
  0.14, which drops `crypto-bigint` 0.5 (RUSTSEC-2026-0387). `cargo audit` and
  `cargo deny` pass.
- `deny.toml` and `.cargo/audit.toml` ignore eight "unmaintained" notices
  published this month, each with a reason: `chrono`, `chrono-tz`,
  `pin-utils`, `humantime`, `unsafe-libyaml`, `zbus_names`, `zvariant` and
  `zvariant_derive`. None is a vulnerability.

## [3.0.1] - 2026-12-12

### Added

- `symbi up --api-keys-file <PATH>` loads the API key store for the runtime
  API, so `/api/v1/*` no longer depends on the legacy `SYMBIONT_API_TOKEN`.
- `symbi api-key create <KEY_ID> --file <PATH>` adds a key to the store and
  prints it once. Only its Argon2 hash is written to the file.

### Security

- Lockfile updates clear nine advisories: `serde_json` 1.0.157
  (RUSTSEC-2026-0649, -0650, -0659), `quinn-udp` 0.5.16 (RUSTSEC-2026-0538),
  `url` 2.5.9 (RUSTSEC-2026-0592), `zstd` 0.13.6, `zstd-safe` 7.4.2 and
  `zstd-sys` 2.2.0 (RUSTSEC-2026-0391, -0398, -0403, -0410).
- Known and not fixed in this release, because each needs a major dependency
  upgrade: `rmcp` 2.2 (RUSTSEC-2026-0457 and -0462, in the OAuth and
  streamable HTTP client features, which Symbiont does not enable),
  `curve25519-dalek` 4.1 (RUSTSEC-2026-0620, AVX-512 backend), `crypto-bigint`
  0.5 (RUSTSEC-2026-0387, via `p256`) and the SQLite bundled with `rusqlite`
  0.31 (RUSTSEC-2026-0459). `cargo audit` and `cargo deny` report them.
- `zip` is now 9.4.1 everywhere it is locked, which clears GHSA-m665-v7pm-7grj
  (dual-header parser differential). It was only a build-time dependency of the
  Swagger UI bundle and a dependency of the optional `embedding-models` feature.
  Getting there required `utoipa-swagger-ui` 10, `utoipa` 6, `axum` 0.8 and
  `candle` 0.11.
- `.cargo/audit.toml` no longer ignores `RUSTSEC-2026-0097`; every locked `rand`
  is patched (#22).
- `rsa` is now 0.10.0 in both lockfiles, which clears GHSA-c38w-74pg-36hr
  (Marvin Attack timing side channel, RUSTSEC-2023-0071). Getting there
  required `jsonwebtoken` 12. `deny.toml` no longer ignores the advisory.
- An HMAC JWT webhook verifier configured with an empty secret now rejects
  every request with a configuration error. `jsonwebtoken` 12 refuses empty
  HMAC keys.
- `cedar-policy` is now 4.15.0 in both lockfiles, which clears
  GHSA-c33x-vcv4-vg3g (missing slot-id validation in JSON policy templates).
- `dompurify` in the `symbi-a2ui` dashboard is now 3.5.1, which clears
  GHSA-hrxw-jjj6-2g2j and GHSA-qm7q-q8h9-jg8q (`SAFE_FOR_TEMPLATES` bypasses).

### Changed

- The legacy `SYMBIONT_API_TOKEN` deprecation warning is logged once per
  process instead of once per request.
- HTTP API routes use the `axum` 0.8 path syntax internally. Request URLs are
  unchanged.
- The OpenAPI document describes `AgentId` as a UUID string and lists
  `AgentState` as a schema of its own.
- The install script (`scripts/install.sh`) only installs the binary. It no
  longer appends a `PATH` line to a shell profile, and it no longer writes
  `symbi.quick.toml` with a generated development token into the current
  directory and prints that token. It prints the `PATH` line to add instead.
  `symbi up` still creates `symbi.quick.toml` when a project has no
  configuration.

### Fixed
- `symbi up --http.token env:VAR` now reads the token from the environment
  variable `VAR`, as the flag's help text says. The flag value was used
  verbatim, so the bearer token was the literal text `env:VAR`. A variable
  that is unset or empty stops startup with an error, and the startup hint
  shows `$VAR` instead of the token's value.

### Documentation

- Add a platform support section to the getting-started guide, in English and
  all five translations: which sandbox tiers and file broker features run on
  Linux and on macOS, and what is unsupported on Windows. The README and the
  security model link to it.
- The offline demo on the docs home page and in the getting-started guide runs
  in a new temporary directory. It used a fixed `/tmp/p` path and wrote the
  example tool into the current directory. Updated in English and all five
  translations.

## [3.0.0] - 2026-10-27

### Fixed

- Include security-catalogue and outbound workflow scripts in the public export;
  release tests verify that workflow script references survive filtering.
- Qualify the packaged Linux binary on Ubuntu 24.04 while retaining the
  Ubuntu 22.04 builder's glibc 2.35 ceiling. The older builder's kernel and Python
  cannot run the qualification driver; publication now depends on the separate
  qualification job consuming the exact archive bytes.
- The installer warns when an older `symbi` earlier on `PATH` shadows the
  newly installed binary.
- Outbound path checks reject encoded parameterized dot segments even when path
  parameters are enabled; ordinary opted-in parameters remain supported.
- Protected HTTP evidence excludes reflected credentials in header names and
  values before hashing, including on incomplete or oversized responses. Store
  identity digests exclude Vault tokens and AppRole secret IDs.
- Vault stores authenticate before reads using configured credentials and TLS
  settings, and correctly retain KVv2 values and version metadata. Ambient Vault
  authentication and certificate settings no longer override explicit config.
- Concurrent credential lookups in one execution share a successful resolution;
  cancellation remains immediate and failed lookups remain retryable.

### Added

- **Registered Landlock execution.** Agents can explicitly select `landlock`
  through the DSL for HTTP and scheduled execution. Landlock is incomparable
  with hosted execution and the container/VM isolation ladder; it does not
  satisfy a Docker, gVisor or Firecracker requirement.
- **Containment qualification.** Release tooling independently verifies broker,
  interrupted-action and external-effect evidence, rejects incomplete evidence,
  and packages qualification for the exact Linux publication binary. The x86-64
  Linux build pins Ubuntu 22.04 and enforces a maximum glibc requirement of 2.35.
- **Optional outbound capabilities.** A new operator-owned `[outbound]` section
  in `symbiont.toml` (`schema_version = 1`, `tenant`, `workspace`, named
  `credentials` and `capabilities`) binds each governed ToolClad HTTP tool to a
  named operation: exact origin, method, path-segment prefix, optional query-key
  allowlist (`allowed_query_keys`), request allowance, byte and time limits, and
  an explicit credential source (`environment` or `secret_store`, with an
  operator-declared `version`). A store failure never falls back to the
  environment. Authority is scoped to one execution, revocable, and recorded in
  protected effect records (capability contract, credential reference/version,
  assignment epoch, request/response hashes; never credential values). Path
  parameters (`;`) are refused unless `allow_path_parameters = true`.
  `symbi tools validate` and `symbi doctor` check the profile without fetching
  credentials. See `docs/outbound-capabilities.md`.
- **Managed inference credential source.** `[managed_cli.inference.credential]`
  selects an explicit `environment` or `secret_store` source for the managed CLI
  inference broker, sharing the outbound resolver, reflection filter and
  execution authority. It is mutually exclusive with `api_key_env`, which
  remains supported.

### Changed

- **Behavior when an outbound profile is active** (no change without
  `[outbound]`):
  - Every HTTP tool in the executor must name a capability bound to its manifest,
    and every capability must have its registered HTTP manifest.
  - Workers dispatched by that executor run without network access; the runtime
    performs capability HTTP itself.
  - Tools declaring `network_egress` without an HTTP backend, and browser-mode
    tools, are refused at configuration validation.
  - Direct (non-governed) `execute` of ToolClad tools is refused; capability
    HTTP requires governed, audited dispatch.
- **Public Rust API.** New public module `symbi_runtime::outbound`
  (`Capability`, `CredentialSource`, `Profile`, `Credential`). New fields:
  `toolclad::manifest::HttpDef.capability: Option<String>`,
  `cli_executor::inference_broker::InferenceBrokerConfig.credential:
  Option<CredentialSource>`, and
  `reasoning::effect_journal::ToolEffect::NetworkRequestStarted.outbound:
  Option<serde_json::Value>`. Struct literals must add `capability: None`,
  `credential: None` or `outbound: None`; serialized configurations need no new
  fields. New functions: `InferenceBrokerConfig::resolve_credential`,
  `ProtectedInference::with_credential` and
  `net_guard::is_private_origin_ip`.
- **Isolation ordering API.** `SecurityTier` no longer implements `Ord`.
  Use `SecurityTier::satisfies` for minimum requirements. Landlock and the
  container/VM ladder are incomparable; neither can substitute for the other.
  Exhaustive matches on `SecurityTier` and `dsl::SandboxTier` must handle
  the new `Landlock` variant.

## [2.0.1] - 2026-10-23

### Fixed

- Convert the non-Unix scheduler's improvement error to the scheduler's boxed
  error representation, fixing Windows compilation without enabling unsupported
  governed execution. CI now checks the Windows CLI before release qualification.
- Add a verification-only release build that exercises all four binary targets
  before tags, crates, release assets or versioned containers are published.
- The repository installer resolves the latest release's versioned archive from
  its checksum manifest, refuses ambiguous entries, and requires SHA-256
  verification before extraction on Linux and macOS.

### Documentation

- Publish exact 2.0.0 qualification evidence and a release-verification guide.
  Update installation paths, Rust requirements, opt-in feature guidance and
  Linux-only Landlock prerequisites in English and all five translations.
  Clarify the Unix requirement for protected execution and provide 2.0.1
  verification commands bound to the public release tag.

## [2.0.0] - 2026-10-23

Brings the in-tree ToolClad implementation in line with the hardened ToolClad
reference (`security/audit-fixes`) and closes thirteen findings from a
comparison review (SY-TC-1..13). Several changes are **breaking by design**: a
control that silently degraded to "off" is worse than one that refuses to load.

### Breaking changes

- **Unknown manifest keys are refused**, in every section, and a manifest that
  fails to load fails the whole `tools/` directory: `symbi up` and
  `symbi tools` exit, and a reasoning run fails `validate_configuration`
  instead of running without the tool. `load_manifests_from_dir` and
  `load_custom_types` now return `Result`. `toolclad.toml` is strict too.
- **String hygiene** for every string-derived type: control characters,
  quotes, backslashes, whitespace and a leading `-`/`+` are refused, values are
  no longer trimmed, and `pattern` is anchored. Opt in per argument with
  `allow_leading_dash` and (with the `exec` form) `allow_whitespace`.
- **`url`** defaults to `http`/`https`, always refuses `file`, `gopher`, `data`,
  `javascript` and similar schemes, refuses userinfo, backslashes and
  non-canonical forms, and passes the canonical URL to argv.
- **Egress policy**: link-local/metadata targets and internal names are always
  refused for `scope_target`, `url`, `ip_address` and `cidr`;
  `block_internal = true` adds the full non-public range table, embedded IP
  literals, CIDR overlap and fail-closed DNS resolution. Egress tools (curl,
  nmap, dig, whois, ... or `network_egress = true`) must set `block_internal`
  on every network-target argument.
- **Command construction**: `exec = [...]` is the canonical form; `template`
  is tokenized at load and refuses a placeholder inside quotes; `{{`/`}}` are
  literal braces; unresolved placeholders are load errors; mappings are only
  `{_<arg>_flags}` (the `{_scan_flags}` alias is gone); `end_of_options = "--"`;
  an interpreter as `argv[0]` needs `allow_interpreter = true`; `argv[0]` must
  match `tool.binary`. `{_output_file}`/`{_evidence_dir}` are refused.
- **HTTP backend**: a placeholder in the URL scheme or host is a load error;
  values are percent-encoded (URL) and JSON-escaped (body); CR/LF in headers
  is refused; the resolved URL is scope-checked when a project scope exists.
- **Ungoverned dispatch removed from the public surface**:
  `ToolCladExecutor::execute_actions` refuses ToolClad calls without an
  authorization grant; `execute_tool`, `execute_mcp_backend_async_with_registry`,
  `SessionExecutor::execute_session_command(_async)` and
  `BrowserExecutor::execute_browser_command` require the new test-fixture
  feature `toolclad-direct` and refuse in production.
- **Risk tier enforced**: `high`/`critical` calls require an exact-call
  approval; generated Cedar policies match `resource.base_tool` (covering
  session and browser sub-commands) and forbid high/critical calls without
  `context.has_human_approval`. Prepared resources carry `risk_tier` and
  `base_tool`.
- **Scope**: a wildcard allow rule matches strict subdomains only (not the
  apex); exclusions still cover the apex. ToolClad's `allowed_*`/`blocked_*`
  scope keys are accepted.
- **Output schema validation is fail-closed** (`status: "schema_error"`);
  `schema_warnings` is gone. `[output] max_bytes` caps capture (default 8 MiB).
- **Landlock `require_network = false` is refused in production**, like Docker
  bridge networking.
- **MCP registry** is read from the project directory; the
  `~/.symbiont/mcp-config.toml` fallback is refused in production.

### Security fixes

- Require HTTP Input JWT issuer/audience configuration, reissue unprefixed API
  keys, and exchange chat credentials for single-use 60-second WebSocket tickets.
- Bind Enterprise runtimes, instruction reviews, audit logs and ORGA traces to
  explicit tenant/workspace owners. Missing Cloud verification records fail closed;
  trusted platform administrators provision verified tenants atomically, while
  self-service signup still requires email verification.
- Derive authentication rate-limit identity from the peer or configured trusted
  proxies. Runtime HTTP connections enforce DNS/IP policy, explicit internal CIDRs
  and no redirects. Remote-bus construction is fallible and honors TLS refusal.
- Skill signatures use `symbi-skill-v2`, binding the trusted domain, name, timestamp
  and complete manifest without ambiguous path/content boundaries. Existing skill
  bundles require re-signing; tool-schema signatures are unchanged.
- Reject oversized RAG documents before side effects: 2 MiB input, 1,024 chunks,
  8 MiB combined chunk text. Audit and ORGA sources are limited to 32 MiB,
  256 KiB per line and 50,000 records; over-limit files must be rotated.

- Keep release tags out of shell source, validate version names before packaging, scope signing and publication permissions to the publishing job, and avoid persisting checkout credentials. Homebrew pushes use credentials only for the push operation.
- Confine skill reads to retained directory handles and reject incomplete scans, linked files, special files, and resource-limit overruns. Scan the instruction bytes returned by the loader, verify signatures against bounded private copies, preserve optional content scanning, and document the loader's status-reporting contract.
- Update affected compatible Rust and UI dependencies across the runtime, fuzz, and Enterprise lockfiles.

- Updated the MCP SDK to the patched 2.x line and refreshed TLS, hashing,
  HTML sanitization and source-map dependencies in the runtime, UI, fuzz and
  Enterprise lockfiles.
- SY-TC-1: URL parser differential (`http://example.com\@169.254.169.254/`
  scoped as example.com, fetched from the metadata address).
- SY-TC-2: raw interpolation in the HTTP backend.
- SY-TC-3: non-governed public dispatch APIs bypassed Cedar.
- SY-TC-4: unknown manifest keys silently dropped; load failures skipped with a
  warning; `input_sanitize` ignored.
- SY-TC-5: no leading-dash rule, no `end_of_options`, no default URL schemes,
  unanchored patterns.
- SY-TC-6: command destinations checked lexically only; Landlock network in
  production.
- SY-TC-7: `risk_tier` unenforced; generated policies missed sub-commands.
- SY-TC-8: session safety rested on author regex (psql `\gexec`/`\c`/`\copy`,
  msfconsole `irb`/`load`/`resource`); the global shell blocklist refused
  legitimate SQL. Sessions now use sink-specific policies, require
  `extract_target` or approval in network-capable sessions, and get no sandbox
  network unless the manifest declares egress.
- SY-TC-9: `ready_pattern` spoofing (now sentinel-anchored) and CSI-only ANSI
  stripping (now all C0/C1 escapes, OSC and DCS included).
- SY-TC-10: MCP registry read from the working directory and home directory.
- SY-TC-11: LLM-authored manifests were not linted; `validate_toolclad` now
  runs the runtime loader plus lints (interpreter, operand without `--`, url
  without `scope_check`).
- SY-TC-12: evidence claims were unimplemented; `[tool.evidence]` now writes a
  0700 per-call directory with `O_EXCL | O_NOFOLLOW` files.
- SY-TC-13: `symbi tools test` printed a substitute-then-split command; it now
  prints the real argv.

### Added

- Optional prefix and rolling prompt caching for supported inference providers,
  with explicit TTL selection and cache-usage observations. Existing defaults
  remain unchanged, and admission and recovery still charge raw token usage.
  See [prompt caching](docs/prompt-caching.md) for integration and limits.

- Optional approved instruction selection for registered HTTP and scheduled ORGA
  agents through `improvement_workflow` metadata. Versions are pinned before queue
  admission, attributed in signed journals and results, and retained for retries.
- Administrative improvement APIs for evidence inspection, explicit activation,
  rollback and enablement. Signed review receipts bind authenticated Console
  reviewers to exact candidates and evaluations under operator-pinned keys;
  receipt import remains available through the OSS CLI.
- An optional Enterprise Console Instruction releases page with evidence review,
  the existing approval inbox, separate import/promotion controls and version
  history. Workspace bindings, role checks, CSRF and egress policy apply.
- New manifest keys: `[tool] network_egress`, `allow_interpreter`, `dispatch`,
  `[tool.limits]`, `[tool.evidence] screenshots`, `[args.*] block_internal`,
  `allow_leading_dash`, `allow_whitespace`, `min_float`, `max_float`,
  `[command] exec`, `end_of_options`, `[output] max_bytes`,
  `[browser.defaults]`, and the Symbiont-only `[session] sentinel_command`;
  the `number` argument type.
- `crates/runtime/tests/toolclad_vectors/`: ToolClad's shared injection and
  scope vector suites, run against Symbiont's validator, loader and scope
  engine.
- `toolclad::manifest::lint` for authoring checks.

### Changed

- Publication requires successful Test and Linux Landlock release qualification
  workflows for the exact source commit on main. A newer failed or unfinished
  check cannot be replaced by an older success. Container builds on main require
  the Test workflow before publishing.
- A repeatable Linux release driver exercises onboarding, file and source grants,
  Git snapshots, managed CLI containment, approved/denied actions, crash recovery
  and reconciliation with synthetic providers and real kernel isolation.
- Shipped manifests use the `exec` form, `block_internal`, `max_bytes` and
  (curl) `allow_whitespace` with `{{http_code}}`; nmap writes its XML report to
  stdout instead of a host path; `grep_files` takes `literal_text`.

### Fixed

- Invocation and reconciliation guards explicitly release their advisory locks
  before returning, including when a duplicated descriptor remains open. A forked
  child cannot release a live parent's guard. Async completion waits for release.
- Minimal-feature builds no longer depend on Cedar-only test fixtures or retain
  helpers whose execution features are disabled.

See [the 2.0 migration guide](docs/migration-2.0.md) for required manifest and Rust
API changes, and [release validation](https://github.com/ThirdKeyAI/Symbiont/blob/v2.0.0/docs/release-2.0-validation.md) for evidence
and limits.

## [1.21.1] - 2026-10-07

Fixes the cross-platform release build. 1.21.0 produced no downloadable
binaries: only x86_64 Linux compiled, and the macOS, Windows and aarch64 Linux
jobs each failed for a different reason, so the release carried no assets at
all. Nothing in the runtime's behavior changes on x86_64 Linux.

### Fixed

- **macOS builds.** The supervisor store passed `mode_t` straight to the
  variadic `openat`. That type is narrower than an `int` on Darwin, which C
  variadics do not allow, so `symbi-sandbox-supervisor` would not compile for
  either Apple target. The mode is now promoted explicitly.
- **aarch64 Linux builds.** Non-replacing rename called glibc's `renameat2`
  wrapper, which only exists from glibc 2.28 and is absent from the aarch64
  cross image, leaving `undefined reference to renameat2` at link time. The
  three call sites now issue the syscall directly through one shared helper.
- **Windows builds.** The non-Unix `Lease` stub was missing `finish_cleanup`,
  added to the Unix implementation in 1.21.0, so the Firecracker module failed
  to compile for Windows even though it refuses to run there.
- **Clippy on Rust 1.99.** `async-trait` 0.1.89 generated a doubled
  `#[must_use]` that the 1.99 lint rejects; updated to 0.1.92. The deprecation
  of `fetch_update` is allowed rather than fixed, because its replacement
  `try_update` is newer than this workspace's 1.89 MSRV.

## [1.21.0] - 2026-10-06

### Added

- Optional OSS governed workflow improvements: versioned instruction artifacts,
  frozen acceptance suites, offline evaluation of signed trial evidence, exact
  operator approvals, guarded activation, rollback and independent signed exports.
  `symbi improvement` manages the lifecycle; ordinary ORGA runs opt in with
  `--improvement`. Existing agents and configurations keep their current behavior.
  The explicit Rust runner API retains normal authorization and shared budgets.

- A `landlock` command tier isolates one-shot commands, custom output parsers
  and the managed CLI child with no daemon, image or helper binary. It is named
  rather than numbered, so existing configurations are unchanged, and it refuses
  to run where the kernel cannot enforce the declared profile. A one-shot command
  receives a domain scoped to that call; the managed CLI child receives one for
  its session, which is a weaker guarantee and documented as such.
- Supervised Firecracker guests run commands, verified MCP sessions, governed
  terminal sessions and managed CLI children. The host checks a fingerprint of
  the guest service sources before sending a command and withholds the request
  until that handshake passes. An independent supervisor owns VM lifetime, so a
  VM cannot outlive it and an orphan is reclaimed against a verified process
  identity rather than a reusable PID. Managed host isolation with jailer, host
  limits and a watchdog is available opt-in.
- Per-operation file grants replace ambient filesystem access. One-shot tools,
  MCP workers and terminal sessions see only their declared inputs and a bounded
  ceiling for new outputs, and Git source queries read through bounded repository
  snapshots rather than the working tree.
- Invocation identities survive retries and interruption across the HTTP input
  server, the CLI, scheduled API invocations and coordinator messages. Dispatch
  outcomes are recorded so an interrupted run can be inspected without replay,
  and SDK reasoning runs require an explicit protected journal.

- Native Linux development workspaces combine Landlock, seccomp, private
  user/mount namespaces and independently supervised cgroups. Commands receive
  declared input snapshots and new output files; publication waits for confirmed
  descendant cleanup. Source queries, Git inspection, parser execution and
  approved shell editing support the native route without Docker or a VM.
- Managed CLI workers use private loopback networking and inherited tool and
  inference connections. An explicit executable setting supports standalone
  user-local installations without granting their containing home directory.
  Read-only access to the primary process's maps/stat metadata supports the
  validated standalone CLI toolchain.
- `symbi init --sandbox landlock` provisions configuration for automatic user
  supervision. The `dev-agent` profile adds prompts and flags for a separate
  source repository, executable and inference settings, then generates read-only
  tools, scoped policies and first-review instructions.
- `symbi doctor` checks native workspaces, private loopback, inherited connections,
  configured CLI startup and confirmed cleanup, with stage-specific remedies.
- Worker capacity inspection links retained workers to their originating signed
  runs and reports staging reservations and Landlock cgroup usage.

### Fixed

- Manual cron admission owns its intent before timer recovery can claim it;
  refused identities retain the specific policy or identity failure and cannot
  replay automatically after a policy change.
- Project `.env` discovery stops at the nearest project root, with subprocess
  initialization tests isolated from ambient developer configuration.
- Update rustls to 0.23.45 and its affected cryptographic dependencies.
- Publish every workspace dependency before its consumer, including both sandbox
  crates; failed uploads cannot pass on progress messages. OSS sync validates the
  filtered tracked tree and retains the public workflow test drivers.

- Container ownership is preserved across runtime failures, so a crashed run no
  longer abandons its worker.
- Documentation states that every isolation tier -- landlock, Docker, gVisor and
  Firecracker -- ships in the OSS runtime. The enterprise README and specifications
  had listed gVisor and Firecracker as licensed features they never were.
- Landlock grants are retained before worker creation; socket and signal scopes
  prevent access outside the worker boundary. Capacity remains charged until
  independent cleanup confirms that all descendants have exited.
- Concurrent lease inspection tolerates completed records disappearing or being
  atomically replaced without losing retained staging charges.
- Timeout settlement closes abandoned provider requests only in the terminating
  budget scope, preserves uncertain usage and avoids duplicate finish records.
- Missing CPU and memory telemetry stays unavailable in the API and operations
  console instead of appearing as measured zero usage.

### Validation

- Held-out routing rejects the frozen improvement candidate on all three trials;
  governance does not claim to improve model accuracy by itself. A separate real
  model and Landlock receipt workflow verifies exact approvals, missing-relay
  refusal, interruption, signed reconciliation without replay and explicit recovery.
  See [phase 2 findings](https://github.com/ThirdKeyAI/Symbiont/blob/v1.21.0/docs/governed-intake-phase2.md) and
  [1.21.0 validation](https://github.com/ThirdKeyAI/Symbiont/blob/v1.21.0/docs/release-1.21-validation.md).

### Deployment

- Native development requires Linux Landlock ABI 6+, seccomp, unprivileged
  user/mount/network namespaces, cgroup v2 delegation, a systemd user manager and
  Python 3. Native interactive PTYs and macOS/Windows backends remain unsupported.
- Drain active workers and restart existing supervisor services with the matching
  runtime build when upgrading. Retain the durable supervisor state directory.

## [1.20.0] - 2026-09-02

Adoption release. Evaluating Symbiont no longer requires a paid API key, and
the first commands in the getting-started guide no longer break in CI or bury
the reader in output.

### Added
- **Local models work.** `OPENAI_BASE_URL` (and the OpenRouter/Anthropic
  equivalents) can now point at any OpenAI-compatible server, so Ollama, vLLM,
  LM Studio and llama.cpp all work with no cloud key. Two separate guards had
  to give way: `reject_ssrf_url` was applied to the operator's own base URL,
  and — less obviously — the HTTP client installed an SSRF-filtering DNS
  resolver, so even after the URL check was dropped `127.0.0.1` worked while
  `localhost` still failed at resolve time. The guard remains on every path
  where a destination is attacker-influenced (ToolClad HTTP backends, SchemaPin
  key discovery); only operator configuration is exempt, since it sits at the
  same trust level as the API key beside it.
- **`symbi dsl --check`** validates a `.symbi` file in one line and sets the
  exit code, so it can gate CI. The `init` epilogue points at it. Previously
  the advertised "Validate" step printed 164 lines of AST with no verdict.
- **A Helm chart for the OSS runtime** at `deploy/helm/symbi`: policies mount
  from a ConfigMap whose checksum rolls the pods on edit, probes hit
  `/api/v1/health/live` and `/api/v1/health/ready`, and the pod runs non-root
  with a read-only root filesystem. Charts were previously enterprise-only.
- **Two offline examples** — `examples/policy-denial` (the Cedar gate deciding
  allow/deny, and why the empty state is fail-closed) and
  `examples/governed-tool` (a `.clad.toml` refusing out-of-set and malformed
  arguments before a command exists). Both run with no API key.

### Changed
- **`symbi init` no longer panics without a terminal.** A non-TTY stdin now
  implies `--no-interact`, so the guide's first command works in Dockerfiles,
  CI steps and piped shells instead of aborting with a Rust backtrace.
- **The README and getting-started guide lead with the paths that need no API
  key.** The offline tool dry-run and policy evaluation come first; running an
  agent, which needs a model provider, follows. Mirrored into all five
  translations.
- Release-binary signatures are verified against a fully anchored cosign
  identity — the workflow file at a tag or `main` ref — rather than an
  unanchored substring that a certificate from any workflow in the repo, or a
  similarly-named repo, would have satisfied.

### Deprecated
- **`CustomDeliveryHandler` / `register_custom_handler`.** No implementation
  or caller exists anywhere in the tree, so the scheduler's
  `DeliveryChannel::Custom` lookup always misses. Deprecated rather than
  removed because it shipped in published crates; slated for removal unless a
  consumer appears.

### Removed
- **The `VectorDatabase` trait, merged into `VectorDb`.** Two identical traits
  (modulo `health_check`) covered the same job, and every backend implemented
  both — the `VectorDb` impls were pure forwarding shims onto `VectorDatabase`,
  ~90 lines each for Qdrant and the no-op backend. Nothing consumed
  `dyn VectorDatabase`; the factory, `ContextManager`, and the integration
  suite all take `dyn VectorDb`. Backends now implement `VectorDb` directly.
  Breaking for code that imported `symbi_runtime::context::VectorDatabase` —
  switch to `VectorDb` (same methods plus `health_check`).
- **The DSL `emit` statement and `on` event handlers.** Both parsed but
  terminated in stubs: `emit` logged and discarded its payload, and an `on`
  handler's body was never executed because nothing dispatches events. They
  were absent from the DSL spec, the docs, the published tree-sitter grammar,
  and every shipped agent — the interpreter accepted syntax the language does
  not define, and silently doing nothing is worse than a parse error. `emit`
  and `on` are no longer keywords, so they are usable as identifiers, matching
  the tree-sitter grammar.
- **The shell's `/exec` and `/verify` commands.** Both were registered,
  completable, documented placeholders that returned "not yet connected".
  Removed from the registry, help, and docs until there is something to wire
  them to.

### Fixed
- Two lints Rust 1.98 introduced (`useless_format`, `drain_collect`).
  `result_large_err` is allowed at module scope in the axum handlers and the
  reasoning loop's typestate transitions, with the reasoning recorded: boxing
  there fights `IntoResponse` and puts an allocation on the loop's hot path.
- Patched `nanoid` (GHSA-2v37-7h3g-55p8), `dompurify`
  (GHSA-55q2-fjhq-7xh7), `postcss`, `js-yaml` and `brace-expansion` in the
  bundled UIs.

- **Latent panics in three CLI truncation helpers.** `symbi run`, `symbi
  cron`, and `symbi skills` truncated display strings with raw byte slicing
  (`&s[..max]`), which panics when the cut lands inside a multi-byte UTF-8
  character — and job names, skill names, and input previews are user data.
  All now delegate to `text_util::truncate_utf8`, as does the equivalent
  boundary walk in `communication::remote`.

### Security
- **`h2` upgraded to 0.4.19** (RUSTSEC-2026-0258, unbounded empty DATA
  frames). A remote peer could hold an HTTP/2 connection open sending empty
  DATA frames without bound — a denial-of-service vector on any surface the
  runtime serves. Caught by the pre-release `cargo audit` sweep, which is why
  it runs.

## [1.19.0] - 2026-07-28

### Added
- **Mode B runs are journalled as they happen.** The policy gate authorizes a
  managed-CLI spawn once and has no say over the subprocess afterward, which
  left everything it did invisible. The child now runs with `--output-format
  stream-json`, and `CliExecutor` gained an optional stdout line sink
  (`with_stdout_line_sink`) so its events can be observed while the run is still
  in flight. `symbi run` uses it to append each tool call, tool result, and the
  closing summary — turn count and permission denials — to
  `.symbiont/audit/mode-b-<session>.jsonl`. Writing live rather than at exit
  matters: a run killed by the wall-clock timeout never returns its buffered
  stdout at all, so a post-hoc parse would lose the trail exactly when it is
  most wanted. Values under keys like `token`/`api_key`/`password` are redacted
  and oversize arguments truncated, so a `Write` call does not put a whole file
  in the audit log. `parse_output` folds the stream back into the same shape the
  `json` format returned, so the printed result is unchanged.
- **Surface-scoped Cedar policies.** `GateOptions` takes a `surface`, and the
  loader now layers `policies/<surface>/*.cedar` on top of the shared
  `policies/*.cedar` set. Flat files stay global, so nothing changes for an
  existing deployment until it creates a subdirectory — but a grant written for
  one entry point can now be kept out of the others' gates. `symbi up` builds
  two gates instead of one (`coordinator` and `http-input`, sharing the same
  escalation queue), since the chat coordinator only gates what the model says
  back while the HTTP input server dispatches real tool calls; `symbi run`,
  `managed_cli` and `symbi-eval` name their own surfaces. This closes a latent
  grant: `policies/orchestrator.cedar` is written for `symbi shell`'s tools
  (`read_file`, `edit_file`, `search`, `save_artifact`) but, being flat, was
  loaded into the coordinator's gate too — harmless only because that surface
  executes no tools. `symbi shell` now prefers
  `policies/shell/orchestrator.cedar` and falls back to the flat path, and the
  policy this repo ships has moved to the scoped location. `symbi init`
  scaffolds no shell policy at all — the shell's tools stay fail-closed until
  an operator writes one, rather than every new project starting with file
  read/write grants it never asked for.
- **Agent-to-agent delegation (in-process).** The chat coordinator now offers a
  `delegate` tool listing the agents loaded from `./agents`; calling it runs that
  agent as a bounded sub-loop and returns its reply to the model as a correlated
  tool result. Recursion is bounded by `max_delegation_depth` (default 3) with
  cycle detection, and every failure — unknown target, cycle, depth exceeded,
  policy denial, or a sub-agent that does not complete — surfaces as an honest
  error rather than a silent or empty success. A delegated run uses an id derived
  from the target's name, so its policy decisions and journal entries are
  attributable and can be named in a Cedar policy, and it is offered the
  coordinator's read-only monitoring tools (not `delegate` — it has no target
  registry of its own). Per-agent toolsets, ToolClad/MCP tools on the chat
  surface, and operator-visible accounting of sub-loop token spend are follow-ups.

### Security
- **Resolving a held action now requires an admin key.** `POST
  /escalations/{id}/approve` and `/deny` read the caller's API key only to
  attribute the decision, never to authorize it, so any key scoped to any
  endpoint could release actions the gate had deliberately held for human
  review — including the escalation an agent's own scoped key had just
  triggered. Both routes now go through `require_admin` first. The legacy
  single-token `SYMBIONT_API_TOKEN` path is unchanged and still admin by
  design.
- **HTTP input no longer serves requests when no authentication is
  configured.** With neither a static token nor JWT verification set up, the
  auth middleware fell through and accepted the request, so a deployment that
  simply forgot to configure auth exposed webhook-triggered agent runs to
  anyone who could reach the port. It now logs the misconfiguration and returns
  401 — failing closed rather than open.
- **Cedar policy files in JSON form are loaded instead of denying everything.**
  `symbi up` read every `policies/*.cedar` as raw Cedar source. The file this
  repo ships is a JSON array of policy entries, so parsing failed, the gate
  ended up with an empty policy set, and *every* action was denied — including
  `respond`, which is why an affected chat surface answered nothing at all
  rather than reporting a policy error. The loader now detects both forms.

### Fixed
- **Mode B no longer forces `dontAsk` on every agent.** The managed CLI child
  was spawned with `permission_mode: "dontAsk"` hardcoded, so every Mode B
  session ran without prompting regardless of what the agent declared. The
  spawn is policy-gated once, but nothing gates the child afterward, which made
  the hardcoded value a blanket grant no agent had asked for. It is now read
  from the agent's `metadata` block; unset omits `--permission-mode` entirely
  and the child keeps its own default, which still prompts for anything outside
  `allowed_tools`. An agent that must run unattended declares
  `permission_mode = "dontAsk"` and owns the trade-off.
- **CWD-swapping tests no longer race.** `secrets_store`'s tests serialize on
  `serial_test`'s binary-wide lock while `orchestrator_executor::with_cwd` used
  a private mutex. The two locks knew nothing about each other, so both mutated
  process-global CWD at once and whichever finished second tried to restore a
  directory the other had already deleted — a reliable failure under
  `cargo test --workspace` that never reproduced in isolation. It had also been
  writing a stray `crates/symbi-shell/.symbi/secrets.enc` into the tree.
- **CI clippy now runs `--all-targets`,** so a warning inside a `#[cfg(test)]`
  module can no longer merge green.
- **`http_input` is now a governed loop, not a free-rein one.** The webhook
  handler's on-demand LLM path previously ran a hand-rolled tool-calling loop
  with none of the runtime's governance: no policy gate, no journal, no circuit
  breakers, no token/iteration budget — yet it advertised the full ToolClad
  toolset (including `nmap_scan`, whose `extra_flags` the model supplies, and
  `curl_fetch`) and ran approved calls through the raw `ToolCladExecutor::execute_tool`,
  bypassing the circuit-breaker-aware dispatch the executor already implements.
  It is started on every `symbi up` and reached over HTTP with no
  administrator in the loop. The hand-rolled loop is deleted; the handler now
  drives `ReasoningLoopRunner::run`, so every model-proposed tool call passes
  through a `ReasoningPolicyGate` before it can execute, dispatch goes through
  the same `ActionExecutor`/circuit-breaker path other entry points use, and
  the run is recorded to a journal.
  - `start_http_input` gains a `policy_gate: Option<Arc<dyn ReasoningPolicyGate>>`
    parameter; `symbi up` passes the same Cedar+escalation gate it already
    builds for Coordinator Chat (hoisted out so both share it instead of each
    risking its own wiring). `None` resolves to **fail-closed**
    (`DefaultPolicyGate::new()`), never permissive — an embedder that forgets
    to pass a gate gets denial for every tool call, not free rein.
  - **Breaking `HttpInputServer` API change:** `with_toolclad_executor(Arc<ToolCladExecutor>)`
    is replaced by `with_executor(Arc<dyn ActionExecutor>)` (defaults to
    `build_tool_executor(Path::new("tools"))` when unset — `ToolCladExecutor`
    when `tools/*.clad.toml` manifests are present, otherwise the honest
    `UnavailableToolExecutor`). New `with_inference_provider(Arc<dyn InferenceProvider>)`
    and `with_policy_gate(Arc<dyn ReasoningPolicyGate>)` builders.
  - **Bedrock: tool results and tool-call echoes reaching the model.**
    `http_input::bedrock::build_converse_request` read a message's `content`
    field with `.as_str()`, which is `None` once a turn carries tool
    calls/results (`content` becomes an array of blocks there) — every tool
    result, and the assistant's own prior tool_use, silently flattened to an
    empty text block on the Bedrock path. The model never saw its own tool
    output and kept re-issuing the same call. The old hand-rolled loop's
    in-iteration duplicate-call dedup partly masked this by refusing to
    re-execute an identical (tool, input) pair within one turn; removing the
    loop removes that mask. Fixed by converting each unified content block
    (`text` / `tool_use` / `tool_result`) into its Bedrock Converse
    equivalent instead of flattening to a bare string; covered by a new
    regression test (`tool_result_content_reaches_the_model_as_non_empty_text`)
    that builds a real tool-result turn via `Conversation::to_anthropic_messages`
    and asserts the built request carries the actual result text.
  - **Response shape (`/webhook` JSON body):**
    - `tool_runs[].tool` is now the label the governed conversation actually
      recorded (`ConversationMessage.tool_name`, i.e. the executor's
      `Observation::source`), not always the bare model-supplied tool name.
      For calls dispatched through `ToolCladExecutor` this carries its own
      `toolclad:<name>` naming convention; denied or schema-rejected calls
      never reach the executor and keep the bare name. This is stated rather
      than papered over: guessing at stripping a prefix that may not even be
      ToolClad's (agent delegation uses `delegate:<target>`) would risk
      fabricating a value that was never actually recorded.
    - `tool_runs` can now include denied and schema-rejected calls (with an
      `output_preview` of `"[Policy denied] ..."` or
      `"[Schema validation failed] ..."`) — previously only executed,
      errored, timed-out, or duplicate-skipped calls appeared, since there
      was no gate to deny anything.
    - `input` and `output_preview` are reconstructed from the same governed
      conversation and are faithful to what the model actually sent/saw: input
      is the assistant's original tool-call arguments (correlated by
      `tool_call_id`), and `output_preview` is a 500-byte UTF-8-safe
      truncation of the tool-result content, matching the previous semantics.
    - New fields: `termination_reason` (the loop's `TerminationReason`,
      e.g. `"Completed"`, `{"PolicyDenial":{"reason":"..."}}`) and
      `iterations` (loop iteration count).
    - `provider` is now lowercase (`"anthropic"`, `"openai"`, `"bedrock"`, …)
      — the `InferenceProvider::provider_name()` convention — instead of the
      previous `LlmProvider`'s `Display` capitalization (`"Anthropic"`).
  - **`cloud-llm` feature now required for the LLM/tool-calling path.** The
    provider is a `CloudInferenceProvider` (gated on the `cloud-llm` feature,
    already enabled by every real consumer — the `symbi` binary, `symbi-shell`,
    `repl-cli`); building `symbi-runtime` with `http-input` alone (as
    `cargo test -p symbi-runtime --features http-input` does) still compiles
    and the webhook/auth/routing layer is fully tested, but that build has no
    `InferenceProvider` to construct, so the LLM path reports "no inference
    provider configured" — the same outcome as "no API key" today.
  - **Custom ToolClad argument types:** `start_http_input` (the production
    entrypoint `symbi up` uses) still loads `toolclad.toml` custom argument
    types, unchanged. `HttpInputServer::start()`'s own generic default
    (`build_tool_executor`, used when no executor was set via `with_executor`
    — today only exercised by direct `HttpInputServer` construction in tests)
    has no project-root context to find that file and does not load them; no
    shipped manifest in this repo uses a custom type, so this has no effect
    on the current tool set.
- **Consolidation continued: DSL `tool_call`, `symbi-eval`, and chat-adapter
  responses now go through a policy gate.** Three more paths identified in
  the same census acted on model output with no governance:
  - **DSL `tool_call` builtin.** `reasoning_builtins::builtin_tool_call` took
    `_ctx: &ReasoningBuiltinContext` — the leading underscore was the bug —
    so `ctx.reasoning_policy_gate` was never read and every DSL `tool_call()`
    dispatched straight to the executor. It now evaluates a
    `ProposedAction::ToolCall` through the gate before dispatch, same as its
    neighbour `builtin_reason`: a caller-installed gate if present, else the
    fail-closed `DefaultPolicyGate::new()` — never permissive by omission. A
    denial (or a gate `Modify` that replaces the call with a non-tool-call
    action) returns `{"status": "denied", "reason": "..."}` rather than a
    Rust-level error, matching this builtin's existing
    `"not_executed"`/`"error"` result shapes. `repl_core::RuntimeBridge`
    gained `set_reasoning_policy_gate`, and `symbi-shell` now installs its
    Cedar+escalation gate there too, so DSL scripts run in the shell share
    the same governance as the orchestrator and fleet runner instead of
    silently falling back to the default. (Other `RuntimeBridge`
    constructors — `repl-cli`, tests, the DSL evaluator fuzz target — are
    unchanged and stay at the fail-closed default.)
  - **`symbi-eval`.** Replaced its hardcoded
    `DefaultPolicyGate::permissive_for_dev_only()` — the only non-test
    permissive gate left in the tree, guarding an executor that shells out
    via `bash -c` for non-mock tasks — with the same `governed_gate` ladder
    every other entry point uses: fail-closed by default, Cedar when
    `policies/*.cedar` is present, permissive only via
    `SYMBI_INSECURE_ALLOW_ALL=1` (with the same warning banner `symbi
    run`/`symbi up` print). **Behavior change for the `symbiont-eval`
    harness:** a non-mock eval task run against a checkout with no
    `policies/*.cedar` will now have every tool call denied unless
    `SYMBI_INSECURE_ALLOW_ALL=1` is set — previously every such task ran
    unrestricted.
  - **Chat adapters (Slack/Teams/Mattermost).** `LlmAgentInvoker::invoke`
    (`symbi up`) completed against the LLM and handed the text straight to
    `ChannelAdapterManager`, which publishes it under the bot identity with
    no gate in between (`channel-adapter` is a community-edition crate with
    no policy engine of its own). `invoke()` now evaluates the completion as
    a `ProposedAction::Respond` through the same Cedar+escalation gate
    `symbi up` already builds for the coordinator and HTTP input, via a new
    `gate_chat_response` helper, before returning it — a denial becomes an
    `Err` that `ChannelAdapterManager` logs as an agent error and never
    forwards to `send_response`. A full `ReasoningLoopRunner` port wasn't
    used here since `AgentInvoker::invoke` returns one completion, not a
    multi-turn loop with its own conversation/budget; a single gate-checked
    `Respond` was used instead. Note: none of the shipped gates
    (`DefaultPolicyGate`, `CedarPolicyGate`, `EscalationGate`) currently deny
    a bare `Respond` action, so this is architectural readiness for
    operator-authored policies more than an immediate behavior change today.

  Left ungated in this pass, tracked rather than overlooked:
  `builtin_tool_call` still builds a fresh `CircuitBreakerRegistry::default()`
  per call, so breaker state has no memory across DSL `tool_call()`
  invocations.
- **Pattern builtins (`director`, `debate`, `map_reduce`) are now bounded.**
  These don't perform a host action — no tool executes, so there is nothing
  for a policy gate to evaluate — but each turns one DSL call into an
  unbounded number of downstream inference calls: `director`'s `assignments`
  list is model-authored (the plan JSON) with one inference call issued per
  assignment, `debate`'s `rounds` is caller-supplied with no upper bound, and
  `map_reduce`'s map phase fanned every `inputs` item out via `try_join_all`
  simultaneously with no concurrency limit. `crates/repl-core/src/dsl/pattern_builtins.rs`
  now enforces named caps instead:
  - `MAX_DIRECTOR_ASSIGNMENTS` (20) and `MAX_DIRECTOR_FIELD_LEN` (4,000 bytes):
    a `director` plan proposing more assignments, or a `worker`/`subtask`
    field longer than either bound, is rejected with an honest error before
    any per-worker inference runs — the plan is never silently truncated,
    it fails outright.
  - `MAX_DEBATE_ROUNDS` (20): `debate` rejects a `rounds` value above the cap
    before the first writer/critic call, so no partial debate runs on a
    rejected round count.
  - `MAX_MAP_REDUCE_CONCURRENCY` (8): unlike the two caps above, this one
    does **not** error. The map phase now runs in chunks of at most this
    many concurrent inference calls (chunked joins) instead of firing every
    input at once; every input is still processed and no result is dropped,
    it just runs in bounded-size batches. This is a scheduling clamp, not a
    data cap, so there is nothing to reject.
- **Mode B now requires an explicit tool allowlist.** The Mode B spawn
  (`src/commands/managed_cli.rs`) was already gated — a synthetic
  `claude_code` `ProposedAction` goes through the policy gate before the
  subprocess starts — but nothing gates the child afterward: it runs with
  `permission_mode: "dontAsk"` for the life of the session, and when the
  agent's DSL metadata carries no `allowed_tools`, `--allowedTools` was
  omitted entirely (`ClaudeCodeAdapter`), so the child fell back to its own
  default tool access. One gate decision was authorizing a whole,
  unrestricted session rather than a bounded one. Per-action gating would
  require the child to call back into Symbiont's gate for every tool use —
  a trust-boundary redesign that stays explicitly out of scope. Instead,
  `run_claude_code` now refuses to spawn when `allowed_tools` is empty, with
  an error naming the agent, pointing at the `metadata { ... }` block of its
  `.symbi` file, and stating plainly that Symbiont's gate authorizes the
  spawn once and cannot restrict the child afterward —
  `allowed_tools` becomes the child's own `--allowedTools` allowlist, the
  only in-session restriction that exists post-spawn. **Behavior break:**
  any existing agent with `executor = "claude_code"` and no `allowed_tools`
  in its metadata, which previously ran with the child's unrestricted
  defaults, now refuses to spawn until `allowed_tools` is added. The shipped
  reference agent (`agents/code_reviewer.symbi`) already declares one and is
  unaffected. No bypass flag was added for this check.
- **UTF-8 panic on model-controlled summary text (`reasoning::knowledge_bridge`).**
  `persist_learnings` joined assistant messages into a working-memory summary
  and truncated over-long results with `&combined[..2000]`, a raw byte-index
  slice. Because the content is assistant (model) output, a multi-byte
  character straddling byte 2000 panics the whole persistence path — reachable
  from the now-governed chat/HTTP RAG flow, i.e. remotely triggerable. The
  truncation now goes through a new `text_util::truncate_utf8` helper that
  backs up to the nearest character boundary; `http_input::server` had its own
  copy of the same logic (`truncate_utf8`, used for system-prompt and
  tool-result previews) which is now deduplicated to this one shared
  implementation instead of two subtly-independent ones. Covered by a
  regression test that constructs a string whose 2000th byte falls inside a
  2-byte `'é'` and asserts truncation completes without panicking.
- **ToolClad shell backend now enforces the manifest's `timeout_seconds`.**
  `ToolCladExecutor::execute_tool` computed the manifest's timeout into a
  `_timeout` binding and never used it, then called the blocking
  `std::process::Command::output()`, which waits for the child to exit no
  matter how long that takes — a hung shell tool (bad args, a command
  reading from stdin that never arrives, or one that simply never exits)
  hung its caller indefinitely. An outer `tokio::time::timeout` at some call
  sites only abandons the *future*; the child keeps running regardless. The
  shell backend now spawns the child with piped stdout/stderr, drains both
  pipes on background threads (polling `try_wait()` while leaving the pipes
  unread would let a child that fills its OS pipe buffer block forever,
  defeating the timeout independent of how the wait loop works), and waits
  with a deadline; on expiry it kills the child, reaps it, and returns an
  error naming the tool and the configured limit. Uses a plain `kill()`
  rather than the SIGTERM→grace→SIGKILL escalation `cli_executor` uses for
  long-running interactive CLI sessions — ToolClad shell tools are short,
  template-built one-shot commands (`curl`, `nmap`, …) with no in-flight
  state worth flushing, and by construction anything reaching this path has
  already failed to exit on its own, so the extra process-group handling and
  nested grace-period wait would add real complexity for no proportionate
  benefit. Success/error shapes, captured stdout/stderr, and duration
  measurement are unchanged for the (still-common) case that finishes in
  time. No new crate dependency was needed. Covered by a regression test
  (`sleep 5` against a 1s `timeout_seconds`, asserting the call returns a
  named timeout error in well under the full 5s) and a normal-success test
  asserting stdout capture is unaffected.
- **Scheduler policy gate wired to cron runs (ahead of real task bodies, not
  a claim that cron is fully governed today).** `scheduler::policy_gate::PolicyGate`
  was fully implemented, exported, and unit-tested, but had zero call sites;
  `CronJobDefinition.policy_ids` was populated when DSL `schedule` blocks
  declared a `policy` and then never read anywhere. Cron is not an ungoverned
  loop *today* only because its task body is a placeholder that shells out to
  `echo … sleep 1` (`scheduler/task_manager.rs`); this wires the check in now,
  at the one seam every cron-triggered run already passes through, so that
  placeholder can be replaced with real agent execution later without the
  gate being forgotten.
  - `CronScheduler` gains an optional `policy_gate` (installed via
    `with_policy_gate(Arc<PolicyGate>)`, mirroring the existing
    `with_agentpin_verifier` builder — an explicit opt-in, not a fail-closed
    default; `None` runs every job same as before). It is evaluated in both
    `trigger_now` and the tick loop, immediately before the agent scheduler
    is invoked — the same choke point both paths already share to run
    identity verification — so neither the manual nor the automatic
    cron-execution path can reach the agent scheduler around it. A `Deny`
    refuses the run; `RequiresApproval` also refuses it (logged as such)
    rather than auto-allowing, since cron has no approval-queue wiring to
    route it to and silently allowing would defeat the point of installing a
    gate. Both are recorded as a `Failed` run (mirroring how identity
    failures are recorded) and counted in a new `CronMetrics::runs_skipped_policy`.
  - `ScheduleContext` is populated only from data already tracked:
    `consecutive_failures`/`total_runs` come straight from the job record;
    `system_load` is left at its default (`0.0`) because no system-level load
    metric is wired into the cron scheduler — stated here rather than
    fabricating a reading, so a `SystemLoadExceeds` rule cannot fire from
    cron yet.
  - Not wired into `symbi up` by default in this change, matching how
    `with_agentpin_verifier` itself is available but not called there today —
    an embedder opts in explicitly rather than the CLI silently gating (or
    silently not gating) cron jobs.
  - **Adjacent finding, not fixed here (out of scope):** the tick loop's
    pre-existing AgentPin identity-check-failure branch contains
    `*active_c.write() = active_c.read().saturating_sub(1);` — acquiring a
    write guard and a read guard on the same non-reentrant `parking_lot::RwLock`
    within one statement, which self-deadlocks. It has no test coverage via
    the tick loop (only via `trigger_now`, which doesn't hit this line), so
    it has never been observed to hang in CI. The equivalent line added for
    the policy-gate refusal path here was written as two separate guard
    acquisitions specifically to avoid this trap.

## [1.18.0] - 2026-07-22

### Added
- **MCP-backed tool execution (`mcp-client` feature).** ToolClad `.clad.toml`
  manifests can route a tool to an upstream Model Context Protocol server over
  stdio via an `[mcp]` block (`server`/`tool`/`field_map`), with servers declared
  in `mcp-config.toml` (per-project, then `~/.symbiont/`). This replaces the
  previous placeholder in `symbi run` and the DSL `reason()`/`tool_call()`
  builtins with real execution; when no `tools/` manifests are present those
  paths now return an honest "no tool backend" error instead of a fabricated
  success. Invocation is SchemaPin-verified fail-closed by default (TOFU key
  pinning; a post-pin key swap at the provider key URL is rejected as
  `KeyMismatch`), with `ToolCladExecutor::with_mcp_verification(false)` as a
  local-dev opt-out. The default build does not pull the MCP client transport.
  See `docs/mcp-tools.md`.
- **Live RAG retrieval in interactive chat.** The WebSocket coordinator now wires
  a real `KnowledgeBridge` (over `StandardContextManager` + LanceDB) into the
  reasoning loop, so knowledge retrieval and the `recall_knowledge` /
  `store_knowledge` tools run for live agents. RAG turns on when built with the
  `vector-lancedb` feature and an embedding provider is configured
  (`EMBEDDING_*` / `OPENAI_API_KEY`); otherwise it stays off with a clear log.
  The previously-silent mock-embedding fallback now warns loudly.
  `SYMBIONT_REQUIRE_REAL_EMBEDDINGS=1` makes the general runtime's context
  manager refuse to start without a configured provider; chat RAG does not
  consult it — with no provider the bridge is simply not built and chat runs
  without retrieval.
- **Reasoning-loop robustness (issue #20).** The ORGA loop now fails over on
  model refusal and no-progress turns instead of stalling; Anthropic requests
  support prompt caching and extra-parameter passthrough; the output-token cap
  is configurable; and 1M-context models report the correct context-window size.

### Fixed
- **Browser tools no longer fabricate success.** `mode = "browser"` ToolClad
  tools were wired live but had no CDP backend, so every command returned a
  fake `"status":"success"` envelope. They now run argument validation and the
  scope deny-by-default guard, then return an honest error (gated behind the new
  `toolclad-browser` feature) until a real Chrome DevTools Protocol backend is
  added. No build enables browser execution by default.
- **MCP tool arguments keep their declared JSON types.** A manifest arg typed
  `integer`/`number`/`boolean`/`array`/`object` is sent to the upstream MCP
  server as the matching JSON type instead of an always-quoted string.
- **MCP tool calls are time-bounded.** A per-call timeout (the tool's
  `timeout_seconds`, capped by the loop's `tool_timeout`) prevents a hung or slow
  MCP server from hanging the caller, including the DSL `tool_call()` path.
- **Anthropic refusals are surfaced.** A model refusal now maps to
  `FinishReason::Refusal` (with a warning on no-progress turns) instead of
  silently no-op'ing tool-driven agents.
- **Backend-less runners are honest.** `symbi run` and the DSL reasoning builtins
  return a clear "no tool backend" error rather than a fabricated success when no
  tools are configured.

### Security
- **`opentelemetry_sdk` 0.31 → 0.32** — clears GHSA-w9wp-h8wv-79jx (W3C Baggage
  unbounded allocation).
- **`serde_with` → 3.21.0** — clears GHSA-7gcf-g7xr-8hxj (KeyValueMap
  serialization panic on empty sequence/map entries).
- **`dompurify` → 3.4.12** (`symbi-a2ui`) — clears GHSA-c2j3-45gr-mqc4
  (`CUSTOM_ELEMENT_HANDLING` sanitizer bypass).
- **`crossbeam-epoch` → 0.9.20** — clears RUSTSEC-2026-0204 (invalid pointer
  dereference in the `fmt::Pointer` impl for `Atomic`/`Shared`); `spin` bumped to
  0.9.9 to drop the yanked 0.9.8.

### Changed
- **`ethnum` → 1.5.3** — 1.5.2 no longer compiles on current stable Rust.

## [1.17.0] - 2026-07-01

### Security
- **Residual trust-boundary hardening.** Closes three audit residuals with
  opt-in, default-off primitives (existing behavior unchanged): a `closed_world`
  flag on `KeyStoreConfig` (and `LocalKeyStore::pin_key_strict`) that rejects
  trust-on-first-use of un-provisioned identifiers (A-10 first-use poisoning);
  `route_grounded_untrusted` / `ticket_severity_untrusted`, which cap
  attacker-controlled ticket text at `High` so it cannot forge a `Critical` and
  reach exec escalation (A-02b); and `verify_chain_anchored`, which verifies a
  critic-audit chain against an external length + head-hash anchor to detect
  tail-truncation (D-05).
- **Dependency advisory.** Updated `anyhow` to 1.0.103 to clear RUSTSEC-2026-0190
  (unsoundness in `Error::downcast_mut()`).

### Added
- **AWS Bedrock provider (off-by-default `bedrock` feature).** `LlmClient` /
  `CloudInferenceProvider` can target Bedrock-hosted models via the Converse API,
  SigV4-signed with the standard AWS credential chain. Select with
  `BEDROCK_MODEL_ID` + `AWS_REGION`. Non-streaming; tool-use supported. Enabling
  the feature pulls `aws-config`/`aws-sigv4`/`aws-credential-types`; default
  builds are unaffected.
- **`.symbi` agents load into the symbi-shell fleet.** DSL agents in `./agents`
  are parsed and registered alongside TOML manifests — addressable with `@name`
  and run through the same governed loop. Declared capabilities map to tools
  (read/write/execute → read_file+search/edit_file/shell; unknown capabilities
  grant nothing; `delegate` stays orchestrator-only). Agents declaring a sandbox
  tier the shell cannot provide (`Tier2`+ or `sandbox: strict`/`moderate`) are
  refused with a pointer to `symbi up`/`symbi run`, never run unsandboxed.
- **Fleet agents can execute their manifest tools.** Agents loaded from
  `./agents` now run through the same governed reasoning loop as the
  orchestrator (Cedar gate + executor + human approval). A tool is callable
  only if it is in the agent's manifest `tools` AND `policies/orchestrator.cedar`
  permits it. `delegate` stays orchestrator-only; `shell` still requires
  `--allow-shell`. Agents with no tools remain conversational (and keep the
  no-fabrication guard). A one-time hint appears when tools are denied solely
  because `policies/orchestrator.cedar` is missing.

### Changed
- **MSRV raised to Rust 1.89.** The dependency tree now requires it
  (`datafusion` 51 needs 1.88, `smol_str` 0.3.5 needs 1.89). The new MSRV CI job
  surfaced that the previously-declared 1.86 no longer builds; `rust-version`,
  CI, and the docs are updated to 1.89.
- **Developer-onboarding docs and contributor tooling.** Fixed the "Your First
  Agent" tutorial (`symbi dsl -f` / `symbi run` instead of the nonexistent `dsl
  parse` subcommand and the arg-ignoring `basic_agent` example), documented
  `cargo install symbi` and the required LLM API key, added a root
  `CONTRIBUTING.md` plus GitHub issue/PR templates, and registered all runtime
  examples explicitly (`context_persistence_test` renamed to
  `context_persistence`). CI now lints feature-gated code at `--all-features`
  with `-D warnings`, tests the major features, and verifies the 1.86 MSRV.
- **Documentation accuracy pass.** Corrected the feature-flag reference table
  (`cron` is default-on; `cloud-llm` covers OpenRouter/OpenAI/Anthropic; added
  `session`/`toolclad-session`/`minimal` rows), replaced the README DSL example
  with valid real-grammar syntax, fixed the `agents/` example count and its
  stale `dsl parse` / `basic_agent` commands, pointed the README build badge at
  the test workflow, refreshed the `docs/contributing.md` crate layout, and
  standardized the install-script URL. The `SYMBIONT_MASTER_KEY`-not-set warning
  now shows how to generate a key, and `symbi agents-md` no longer refers to the
  legacy `.dsl` extension.

### Fixed
- **`.symbi` agents now load with the real DSL grammar.** symbi-shell parses
  `.symbi` files with the tree-sitter `symbi-dsl` parser (the same one `symbi
  run` uses) instead of a minimal subset parser, so the full-grammar agents in
  `agents/` actually load. The fail-closed sandbox gate now refuses any agent
  that declares a `with { sandbox = ... }` tier (the in-process shell provides no
  container isolation) — run those via `symbi up`/`symbi run`.
- **symbi-shell fleet agents no longer fabricate tool execution.** Fleet agents
  are conversational only (no executor wired yet), so an agent prompted like a
  scanner would *describe* running a command and then invent its output — e.g.
  fabricated vulnerability findings. Every fleet agent's system prompt now carries
  an explicit constraint: it cannot execute tools/commands/network, and must never
  claim to have run anything or invent results.

## [1.16.0] - 2026-06-25

### Added
- **`symbi-shell` is now a published crate.** The interactive agent
  orchestration shell ships to crates.io for the first time in this release.
- **symbi-shell agent fleet + governed delegation.** The shell auto-loads agents
  from `./agents` (TOML manifests); the orchestrator delegates tasks to them
  through the governed communication path (policy-checked + audited). Manage with
  `/agents list|load|reload`. `.symbi` agents are detected but deferred (loading
  them with their policy/sandbox enforced is on the roadmap).
- **symbi-shell governed orchestrator tools.** The orchestrator's reasoning loop
  now runs under a Cedar policy gate loaded from `policies/orchestrator.cedar`
  (deny-by-default; missing/invalid policy falls back fail-closed, never
  allow-all) — this is what lets the orchestrator's tools actually run, governed.
  New read-only tools `read_file` and `search` (repo-rooted, path-sanitized).
- **symbi-shell HITL mutating tools.** The orchestrator can `edit_file`
  (repo-confined writes) and, behind a default-off `--allow-shell` opt-in, run
  `shell` commands — each requiring **human approval** via the EscalationGate,
  surfaced in the local Gate panel (`Ctrl+G`), fail-closed on timeout. `shell` is
  triple-gated: unavailable unless `--allow-shell` (not advertised, executor
  refuses, and Cedar permits it only then). (Per-agent tool grants remain deferred
  until fleet agents can call tools.)
- **symbi-shell direct agent addressing.** Talk to one fleet agent directly with
  `@<name> <message>` or `/agent use <name>` (focus mode) — a governed, per-agent
  threaded conversation; the footer shows the active addressee. `/agent clear`
  returns to the orchestrator.
- **Inter-agent session-type conformance (experimental).** New `symbi-session` crate: multiparty session-type projection (global protocol → per-role FSM) + a runtime `SessionMonitor` wired into `CommunicationPolicyGate`, so a *sequence* of inter-agent messages is checked against an agreed choreography (ordering/branching), not just per-message authorization. Under an active session the DSL primitives auto-derive the protocol label from the FSM (the agent names only the recipient), illegal transitions are denied with precise diagnostics fed back to the loop, and stalled sessions fail closed to an `Aborted` state. Every transition (allowed/denied) is recorded to a tamper-evident Ed25519 hash-chained **transcript** (offline-verifiable via `RuntimeBridge::session_transcript()`). No DSL syntax yet, and cross-instance propagation is not wired; sessions are opened via `RuntimeBridge::open_session`. Gated behind the **`session` cargo feature, off by default** — default builds don't compile the crate or its wiring; enable with `--features session`. See [Session Types](docs/session-types.md).
- **Human-in-the-loop approvals.** A runtime held-action escalation queue holds agent actions that require human approval (block-with-timeout, fail-closed) and lets operators approve/deny them in real time via a new REST API (`/api/v1/approvals`), the new **Gate panel** in `symbi-shell` (`/gate`, `Ctrl+G`), or chat (`/symbi gate approve|deny <id>` over Slack/Teams/Mattermost, allowlist-authorized). Config: `[escalation]` + `SYMBIONT_ESCALATION_TIMEOUT` / `SYMBIONT_REQUIRE_APPROVAL_TOOLS`.

### Changed
- **`symbi` now auto-loads a project-local `.env`.** On startup the CLI reads `.env` from the working directory (additively — real environment variables still take precedence and are never overridden), printing `Loaded environment from <path>` to stderr. This closes the `init` → `up` loop: the `SYMBIONT_MASTER_KEY` that `symbi init` generates in `.env` is now picked up automatically by a local `symbi up`/`run`, instead of requiring a manual `source .env`.
- **`symbi init` output polish.** The "Next steps" block now prints last (after `.env` and `docker-compose.yml` are written) instead of mid-output, and presents clearer guidance: `Validate` / `Run` (with `docker compose up` recommended for the default Docker tier, and `symbi up` noted to load `.env`) / `Update`.
- **agentpin bumped to 0.3.0.** Picks up the new credential-verification
  surface; capability taxonomy validation is available but left off by default
  to preserve existing behavior.
- **MSRV raised to Rust 1.86** (required by agentpin 0.3.0's icu_* dependencies).

### Security
- Bumped transitive `quinn-proto` to 0.11.15 to address RUSTSEC-2026-0185
  (remote memory exhaustion via unbounded out-of-order stream reassembly).

### Removed
- Dead code and unused dependencies: the unused `completer.rs`, the
  `AstVisitor`/`AstVisitorMut` traits, `session_exists()`, and the
  `tree-sitter-{rust,python,javascript,typescript}`, `walkdir`, `tokio-test`,
  and `criterion` dependencies from `symbi-dsl`.

## [1.15.2] - 2026-06-09

**Patch: Cedar policy enforcement is on by default in the `symbi` binary.**

### Fixed
- **Cedar enabled by default in the `symbi` binary.** The `cedar` feature was in `symbi-runtime`'s defaults but not the binary's, and the binary's `try_wire_cedar_policy_gate` / `symbi policy` are `#[cfg(feature = "cedar")]`. So a default `cargo build` of `symbi` compiled out the Cedar wiring — `symbi up`/`run` fell back to the fail-closed gate and `symbi policy evaluate` was a no-op. Added `cedar` to the binary's `default` features so Cedar policy enforcement is active out of the box.

### Crate versions
| Crate | Version |
|-------|---------|
| `symbi` | 1.15.2 |
| `symbi-runtime` | 1.15.2 |
| `symbi-dsl` | 1.15.2 |
| `repl-core` | 1.15.2 |
| `repl-cli` | 1.15.2 |
| `repl-proto` | 1.15.2 |
| `repl-lsp` | 1.15.2 |
| `symbi-shell` | 1.15.2 |

## [1.15.1] - 2026-06-09

**Patch: `symbi init` agent templates now parse cleanly.** The generated agents tripped `symbi dsl` warnings; no runtime/API changes.

### Fixed
- **Missing statement terminators.** All four `symbi init` templates (`assistant`, `dev`, `coordinator`, `worker`) omitted the `;` the grammar requires, producing MISSING-token parse errors (`Parse errors in …`) on the generated agents. Semicolons added.
- **`dev` template invalid DSL.** It used an `executor { }` block (not a valid agent item), the `and` keyword (grammar uses `&&`), and `audit: … with signature` (policy rules accept only an optional `if`). The executor config now uses the Mode B metadata convention (`executor = "claude_code"`, `model`, `allowed_tools`), and the policy syntax is corrected — so `dev-agent` is a functional managed agent.
- **Sandbox tier aliases.** `WithBlock::parse_sandbox_tier` now accepts `tier1`/`tier2`/`tier3` (→ `docker`/`gvisor`/`firecracker`), matching the docs and example agents; this clears the `Invalid sandbox tier` extraction warning on `data_validator.symbi` and others.

### Added
- Regression test asserting every `init` template parses without errors and exposes an extractable sandbox tier.

### Crate versions
| Crate | Version |
|-------|---------|
| `symbi` | 1.15.1 |
| `symbi-runtime` | 1.15.1 |
| `symbi-dsl` | 1.15.1 |
| `repl-core` | 1.15.1 |
| `repl-cli` | 1.15.1 |
| `repl-proto` | 1.15.1 |
| `repl-lsp` | 1.15.1 |
| `symbi-shell` | 1.15.1 |

## [1.15.0] - 2026-06-09

**Feature + security-hardening release.** Adds the Mode B governed-Claude-Code path and typed+grounded inter-agent decisions, and folds in the full remediation of the `symbi-codered` `473178fd` engagement. Several security fixes change default behavior — see **Changed** for upgrade notes.

### Added
- **Mode B — governed Claude Code subprocess.** An agent whose metadata declares `executor = "claude_code"` now runs by spawning a governed Claude Code subprocess via the runtime's `CliExecutor` instead of the ORGA reasoning loop. `symbi run code_reviewer --target <dir>` evaluates the spawn through the policy Gate, injects the `SYMBIONT_*` env handshake (`SYMBIONT_MANAGED`, `SYMBIONT_SESSION_ID`, `SYMBIONT_BUDGET_TOKENS`/`_TIMEOUT`, `CLAUDE_PROJECT_DIR`) so the `symbi-claude-code` plugin defers its hooks to the outer Gate, loads the plugin via `--plugin-dir`, and wires the stdio `symbi mcp` back-channel via `--mcp-config --strict-mcp-config`. New `symbi run` flags: `--target`, `--max-turns` (primary cooperative bound), `--budget-timeout` (wall-clock backstop), `--budget-tokens`, `--plugin-dir`. New `agents/code_reviewer.symbi` reference agent. The `cli-executor` feature is now **enabled by default** in the `symbi` binary.
- **Typed + grounded inter-agent decisions.** `LoopState.trusted_context` carries runtime-populated, non-model context into Cedar policy evaluation; `ArgDef.feeds_decision` flags free-text args that feed privileged decisions (now lint-checked); Cedar requests are grounded in trusted context. Includes a typed+grounded triage manifest + Cedar policy reference and a decision-reference module.
- **Opt-in `tool_choice`** on `InferenceOptions` / `LoopConfig`.

### Changed
- **Scheduler `LogFile` delivery is now confined to an allowlisted base directory** (`SYMBIONT_LOG_DIR`). Paths escaping it via `..`, absolute paths, or symlinks are refused, and log-file delivery is **fail-closed (disabled) when `SYMBIONT_LOG_DIR` is unset**. *Upgrade note:* set `SYMBIONT_LOG_DIR` to keep using `LogFile` delivery channels.
- **Browser executor `navigate` now denies by default** when a `[browser]` manifest declares no `scope` (previously fail-open). *Upgrade note:* add an explicit `[browser.scope]` to navigate-capable manifests.
- **OPA policy engine refuses plaintext HTTP to non-loopback hosts** (fail-closed) unless `SYMBIONT_OPA_ALLOW_INSECURE=1`; sends `SYMBIONT_OPA_AUTH_TOKEN` as bearer auth when set.
- **E2B sandbox requires `https` to an `e2b.dev` host** (or a host in `SYMBIONT_E2B_ALLOWED_HOSTS`) before shipping code + the API key.
- **API key store refuses group/other-readable key files** on unix (mirrors `crypto.rs`).
- **`CliExecutor` process termination is now graceful** (SIGTERM → grace period → SIGKILL) so a killed child can flush output and clean up.
- **Cedar policy linter relocated** to `.github/scripts/lint-cedar-policies.py` so it survives the OSS sync (was `scripts/`, which is excluded).
- Conversation truncation preserves `tool_use`/`tool_result` pairing; context-truncation logging lowered from `warn` to `debug`.

### Security
- **Full remediation of `symbi-codered` engagement `473178fd`** (10 fixed/hardened, 11 verified false positives, 1 accepted risk): scheduler log-file path traversal (CWE-22, PoC-reproduced), browser fail-open scope (SSRF), OPA decision spoofing over plaintext HTTP, E2B arbitrary-endpoint SSRF / key exfiltration, API-key file permissions, SchemaPin fetched-key PEM validation, CI workflow least-privilege (`permissions: contents: read`), Dockerfile `HEALTHCHECK`, and OpenAPI `maxItems` bounds. `// SAFETY:` comments added to audited libc/FFI `unsafe` blocks.

### Fixed
- Mode B: dropped `--bare` from the spawned `claude` invocation — it skipped reading `~/.claude` (credentials included) and broke subscription-login auth.
- Derive `Default` for `ToolChoice` (clippy) instead of a manual impl.

### Crate versions
| Crate | Version |
|-------|---------|
| `symbi` | 1.15.0 |
| `symbi-runtime` | 1.15.0 |
| `symbi-dsl` | 1.15.0 |
| `repl-core` | 1.15.0 |
| `repl-cli` | 1.15.0 |
| `repl-proto` | 1.15.0 |
| `repl-lsp` | 1.15.0 |
| `symbi-shell` | 1.15.0 |

## [1.14.3] - 2026-05-25

**Dependency hygiene patch.** Consolidates the workspace onto a single tree-sitter major and clears a transitive OpenSSL CVE. No public API or CLI surface changes; no security-posture regressions.

### Changed
- **tree-sitter 0.20 → 0.26** (workspace-wide). `crates/dsl` was bumped to align with downstream consumers (notably `symbi-codered`'s cartographer) that pin 0.26, and `crates/symbi-shell` was bumped to match so the workspace no longer ships two tree-sitter majors. Inverse `cargo tree` now shows a single `tree-sitter v0.26.9`. Language crates moved alongside: `tree-sitter-rust 0.20 → 0.24`, `tree-sitter-python 0.20 → 0.25`, `tree-sitter-javascript 0.20 → 0.25`, `tree-sitter-typescript 0.20 → 0.23`. Code edits were the mechanical 0.26 API migration (`Parser::set_language(&Language)`, `Node::child(u32)`); `crates/dsl/src/lib.rs`, `crates/dsl/src/format.rs`, and `crates/dsl/tests/parser_tests.rs` were updated to match.

### Security
- **openssl 0.10.79 → 0.10.80** (CVE-2026-45784 / GHSA-phqj-4mhp-q6mq). Patches an out-of-bounds write in `CipherCtxRef::cipher_update_inplace` for AES-KW-PAD ciphers. Exposure is transitive only (via `reqwest → hyper-tls → native-tls`); no source under `crates/` or `tools/` invokes the vulnerable code path, so this is hygiene rather than active-exploit remediation. Applied to both the root `Cargo.lock` and `tools/fuzz/Cargo.lock`; closes Dependabot alerts #75 and #76.

### Fixed
- **`security_tests.rs` build break.** Commit `198aed0` (security hardening) removed the file-level `static ENV_MUTEX: Mutex<()>` while leaving the seven `ENV_MUTEX.lock()` callsites inside `mod native_sandbox_tests`. The mutex is now defined inside that module, restoring `cargo test -p symbi-runtime --test security_tests` to a buildable state. `just check`'s `cargo test --all-features` had been masking this because it runs only the root `symbi` package's tests, not the workspace.

### Known issues
- Five `sandbox::native::tests::*` lib tests in `symbi-runtime` (`test_native_runner_creation`, `test_native_bash_execution`, `test_native_execution_with_env_vars`, `test_native_execution_timeout`, `test_output_truncation`) fail in local dev environments with `"Working directory '/tmp/symbiont-native' is within blocked host path '/'"`. This is pre-existing on `main` (predates v1.14.3) and stems from the `NativeRunner` working-dir validator considering `/` a blocked host path; the tests need an explicit allowlist that production code paths configure but the test setup does not. Tracked for a follow-up; unrelated to anything in this release.

### Crate versions
| Crate | Version |
|-------|---------|
| `symbi` | 1.14.3 |
| `symbi-runtime` | 1.14.3 |
| `symbi-dsl` | 1.14.3 |
| `repl-core` | 1.14.3 |
| `repl-cli` | 1.14.3 |
| `repl-proto` | 1.14.3 |
| `repl-lsp` | 1.14.3 |
| `symbi-shell` | 1.14.3 |

## [1.14.2] - 2026-05-21

**Closes the v1.14.0 "fail-closed without a policy backend compiled in" trap.** Published `symbi` binaries (crates.io, Docker, GitHub Release tarballs) now ship with Cedar in the default feature set and `symbi up` / `symbi run` auto-wire `CedarPolicyGate` from `policies/*.cedar` files at startup. The fail-closed `DefaultPolicyGate::new()` default introduced in v1.14.0 stays in place as the fallback when no policy files are present; nothing about the security posture regresses.

### Added
- **Cedar in default features.** `symbi-runtime`'s `default` feature set now includes `cedar`, and the binary crate's `symbi-runtime` feature pin lists `cedar` explicitly. Operators who pin `OpaPolicyGateBridge` or a custom `ReasoningPolicyGate` can still opt out with `cargo build --no-default-features --features "keychain,vector-lancedb"`. (Fixes the v1.14.0 UX where `cargo install symbi` shipped without the only in-tree policy backend, leaving every tool call denied by the fail-closed default.)
- **`try_wire_cedar_policy_gate()` helper** in `src/commands/up.rs` (`pub(super)`, reused by `src/commands/run.rs`). On startup, when the `cedar` feature is compiled in AND `policies/` contains at least one `*.cedar` file, the helper constructs a `CedarPolicyGate::deny_by_default()` and loads each file as a named policy. If the directory is missing, empty, or every file fails to read, the helper returns `None` and the existing fail-closed `DefaultPolicyGate::new()` fallback is used. `--insecure-allow-all` / `SYMBI_INSECURE_ALLOW_ALL=1` still takes precedence over both. Per-file Cedar syntax validation is deferred to evaluation time; malformed policies produce explicit `LoopDecision::Deny` reasons (consistent with the deny-by-default fallback).
- **`CedarPolicyGate` and `CedarPolicy` re-exported** from `symbi_runtime::reasoning` (feature-gated) so downstream embedders can wire the gate without reaching into the `cedar_gate` submodule.

### Changed
- **Docs**: `docs/getting-started.md` feature flag table flips the `cedar` default to **Yes** with the auto-wire description; the "Cedar Policy Engine" subsection now documents the auto-wire contract and the `--no-default-features` opt-out instead of the old `--features cedar` build example. `docs/security-model.md` gains a "Default-on since v1.14.x" paragraph describing the auto-wire base (`deny_by_default`), the `policies/*.cedar` discovery rule, and the fail-closed fallback. All 5 translations (de, es, ja, pt, zh-cn) of both docs updated to match.

### Crate versions
| Crate | Version |
|-------|---------|
| `symbi` | 1.14.2 |
| `symbi-runtime` | 1.14.2 |
| `symbi-dsl` | 1.14.2 |
| `repl-core` | 1.14.2 |
| `repl-cli` | 1.14.2 |
| `repl-proto` | 1.14.2 |
| `repl-lsp` | 1.14.2 |
| `symbi-shell` | 1.14.2 |
| `symbi-invis-strip` | 0.3.0 (unchanged) |
| `symbi-approval-relay` | 0.1.1 (unchanged) |
| `symbi-channel-adapter` | 0.1.3 (unchanged) |

## [1.14.1] - 2026-05-18

**Hotfix for v1.14.0 release workflow + integration tests.** v1.14.0's binaries and `cargo publish` to crates.io did not ship: the GitHub Actions workflow YAML captured at the v1.14.0 tag commit had two issues that prevented the tag-triggered jobs from running. v1.14.1 is identical in source-level security posture to v1.14.0 — see the v1.14.0 entry below for the full audit response.

### Fixed
- **`dtolnay/rust-toolchain` action invocation**: the SHA-pinned form (added in v1.14.0 H6) requires an explicit `with: toolchain: <version>` input — the older ref-as-toolchain inference (`@stable`) only works when the action is consumed by ref name, not by SHA. Three workflow sites in `.github/workflows/{test,publish,release-binaries}.yml` now pass `toolchain: stable`. (The `fuzz` job's second invocation was already correct, pinning `nightly-2026-02-21`.)
- **`tools/fuzz` CI list**: dropped `sse_jsonrpc_parsing` from the hardcoded fuzz-target list in `.github/workflows/test.yml`. The corresponding source was removed in v1.14.0 as part of the Composio MCP removal but the workflow YAML was not updated, causing the fuzz job to fail on `cargo fuzz run sse_jsonrpc_parsing`.
- **`crates/runtime/tests/http_input_integration_tests.rs`**: the test fixture seeded `cors_origins: ["*"]`, but v1.14.0's M1 fix refuses the wildcard at server startup. The integration tests therefore failed with `Connection refused` for the whole file (9/9 tests). Test fixture now uses the explicit loopback origin (`http://127.0.0.1:<port>`); the `test_cors_headers_when_enabled` preflight is rewritten to send the matching `Origin` header so it actually exercises the allowlist path. Local `cargo test -p symbi-runtime --test http_input_integration_tests --features http-input` is green (9/9 pass).

### Crate versions
| Crate | Version |
|-------|---------|
| `symbi` | 1.14.1 |
| `symbi-runtime` | 1.14.1 |
| `symbi-dsl` | 1.14.1 |
| `repl-core` | 1.14.1 |
| `repl-cli` | 1.14.1 |
| `repl-proto` | 1.14.1 |
| `repl-lsp` | 1.14.1 |
| `symbi-shell` | 1.14.1 |
| `symbi-invis-strip` | 0.3.0 (unchanged) |
| `symbi-approval-relay` | 0.1.1 (unchanged) |
| `symbi-channel-adapter` | 0.1.3 (unchanged) |

## [1.14.0] - 2026-05-18

**Security audit response release.** Implements every finding in `SECURITY_AUDIT.md` (5 CRITICAL, 7 HIGH, 10 MEDIUM, 9 LOW). Out-of-band operator items live in `SECURITY-OPS.md`.

### Removed (BREAKING)
- **Composio MCP integration + SymbiBot autonomous-posting feature** removed entirely (SECURITY_AUDIT.md C3). Affected surface: the `composio` Cargo feature flag, `ComposioToolExecutor`, the `crates/runtime/src/integrations/composio` module, the `symbiont_mcp add` / `symbiont_mcp list` CLI subcommands, the `crates/runtime/examples/composio_smoke_test.rs` example, and the `tools/fuzz/fuzz_targets/sse_jsonrpc_parsing.rs` fuzz target. Env vars `COMPOSIO_API_KEY` and `COMPOSIO_MCP_URL` are no longer read. Bring your own `ActionExecutor` for external tool dispatch — Composio dispatched LLM-supplied tool names without a static allowlist or TLS pinning.
- **`SYMBIONT_ALLOW_NO_JWT_AUDIENCE` env-var escape hatch** removed (SECURITY_AUDIT.md M2). Every JWT verifier now requires an explicit `aud` configuration unconditionally.

### Changed (BREAKING)
- **`symbi up` / `symbi run` default policy gate is now fail-closed** (SECURITY_AUDIT.md C2 / M3). `DefaultPolicyGate::new()` returns `LoopDecision::Deny` for every `ToolCall` and `Delegate` action with an explicit reason; `Respond` actions remain allowed. The previous binary hard-coded `DefaultPolicyGate::permissive()`, which silently allowed every tool call and delegation. Wire `CedarPolicyGate` / `OpaPolicyGateBridge` / your own `ReasoningPolicyGate` impl, or opt into the dev-only permissive mode via `--insecure-allow-all` (or `SYMBI_INSECURE_ALLOW_ALL=1`) with a loud stderr banner.
- **`DefaultPolicyGate::permissive()` renamed to `DefaultPolicyGate::permissive_for_dev_only()`** and marked `#[doc(hidden)]`. It now emits a `tracing::warn!` on every evaluated action so insecure permissive mode is visible in production logs.
- **`bundled docker-compose.test.yml` now requires `SYMBIONT_API_TOKEN`** (no `testtoken123` default) and binds published ports to `127.0.0.1` rather than `0.0.0.0` (SECURITY_AUDIT.md C5). `VM_HOST` is also required; `.env.example` is included.
- **JWT verifier algorithm allowlist** (SECURITY_AUDIT.md C4). ES256 and EdDSA only for the asymmetric `Authorization: Bearer` path; HS256 only for the HMAC webhook-signature path. `RS256`/`RS384`/`RS512`/`PS256`/`PS384`/`PS512` and `none` are rejected at both the header-inspection guard and the `Validation::algorithms` allowlist. Neutralizes RUSTSEC-2023-0071 (`rsa` Marvin Attack reachable through `jsonwebtoken`) on every path operators control. The Microsoft Teams adapter (`crates/channel-adapter/src/adapters/teams/auth.rs`) still uses RS256 because the Bot Framework protocol requires it; that surface is bounded to MS-signed tokens.
- **`symbi-invis-strip` 0.3.0**: forbidden range expanded with U+00AD (soft hyphen), U+0300..=U+036F (combining diacritical marks), and U+2070..=U+209F (superscript/subscript forms); `detect_injection_patterns` now NFKC-normalises input (closes fullwidth and math-alphanumeric homoglyph bypasses), adds a compact-projection scan (catches post-strip word concatenation), and flags Latin+Cyrillic mixing with a synthetic `mixed-script` marker. New `unicode-normalization` dependency. 7 new `bypass_proofs` regression tests cover each bypass class. (SECURITY_AUDIT.md H5)

### Added
- **`SYMBI_REJECT_LEGACY_API_KEYS=1` env var**: short-circuits the deprecated O(n) Argon2 scan for unprefixed API keys (returns `None` with a warn log). Operators should re-issue every key in `keyid.secret` format. The legacy path will be removed in the next minor release. (SECURITY_AUDIT.md M6)
- **`SYMBI_UNSAFE_NATIVE_SANDBOX=1` env var**: required (in addition to `SYMBI_ENV` not being `production`) to construct the `native` sandbox runner at runtime. The `native-sandbox` Cargo feature now also fails to compile in release builds via a top-of-module `compile_error!`. (SECURITY_AUDIT.md H4)
- **Tool-call argument validation against the declared JSON Schema** (SECURITY_AUDIT.md M4). Arguments produced by the LLM are validated before the policy gate runs; non-object arguments and schema-violating arguments are rejected as `LoopDecision::Deny`.
- **`Secret` has a hand-written `Serialize` impl that emits `"value": "[REDACTED]"`** (SECURITY_AUDIT.md M7). Derived `Deserialize` retained. Regression test asserts the JSON output never leaks the plaintext.
- **`symbi-approval-relay` 0.1.1**: Slack timestamp delta widened to `i128` + `saturating_sub` to mirror the channel-adapter pattern. (SECURITY_AUDIT.md L4)

### Fixed
- **Scheduler shell-injection sink** (SECURITY_AUDIT.md C1). `scheduler/task_manager.rs` no longer interpolates `task.config.dsl_source` into `sh -c`. The DSL is written to disk and passed via `$1` argv with a quoted-literal script.
- **Toolclad `session.startup_command` shell-injection** (SECURITY_AUDIT.md H1). Parsed via `shlex::split` and executed as argv; empty / metacharacter-bearing tokens rejected.
- **Firecracker host `/tmp` working directory** (SECURITY_AUDIT.md H3). Production path now uses per-uid `/run/symbi/agent_<id>` (0700) with `<temp>/symbi-<uid>/agent_<id>` fallback. Avoids cross-user `/tmp` races.
- **Docker sandbox `-e KEY=VALUE` env smuggling** (SECURITY_AUDIT.md M5). Environment is now written to a 0600 tempfile and passed via `--env-file`. Env keys containing `=`, newlines, or NULs are rejected.
- **HTTP-input CORS wildcard `"*"` accepted at startup** (SECURITY_AUDIT.md M1). Server now returns a `RuntimeError::Configuration` and refuses to start when the wildcard is configured.
- **HTTP-input error response logging** (SECURITY_AUDIT.md L1). Replaced `tracing::debug!` of the full `Display` string with `tracing::info!` of a stable enum-tag (`Configuration`, `Security`, etc.) plus the public message. No more internal path leaks.
- **Empty `ApiKeyStore` silent legacy fallback** (SECURITY_AUDIT.md L3). When a key store is configured but contains no records, a one-shot `tracing::error!` fires before falling back to the legacy env-var auth.
- **`approval-relay` Slack timestamp `i64::abs` overflow** (SECURITY_AUDIT.md L4). Widened to `i128 + saturating_sub`.
- **`Dockerfile` base images pinned by `@sha256:` digest** (SECURITY_AUDIT.md L6). `rust:1.88-slim-bookworm@sha256:38bc5a86…`, `debian:bookworm-slim@sha256:67b30a61…`.
- **`Dockerfile` HEALTHCHECK probes the HTTP server** (SECURITY_AUDIT.md L7). `curl -fsS http://127.0.0.1:8080/api/v1/health` with the original `/proc/net/tcp` socket-listen check as a fallback for HTTP-Input-only deploys.
- **All third-party GitHub Actions SHA-pinned** (SECURITY_AUDIT.md H6). Every `uses:` line carries a 40-char commit SHA with a trailing version comment. `cargo install cargo-fuzz` pinned to `0.13.1 --locked`. PR-only jobs now run with `permissions: contents: read` only (SECURITY_AUDIT.md M9).
- **`deny.toml`**: stale ignores `RUSTSEC-2026-0097` and `RUSTSEC-2026-0002` removed; `RUSTSEC-2023-0071` (`rsa` Marvin Attack) documented as a runtime-mitigated ignore pointing at the JWT verifier allowlist (SECURITY_AUDIT.md M8).
- **`config.rs` weak-token guard extended** (SECURITY_AUDIT.md C5 belt-and-braces). Rejects `testtoken123` literally and any token starting with `test` (case-insensitive) shorter than 20 chars. Prevents re-introduction of the historical compose default.

### Migration notes
- **No replacement for Composio.** Implement your own `ActionExecutor` for external tool dispatch. If you were using `ComposioToolExecutor` directly, see the v1.7.0 phase guidance in `ROADMAP.md` for the `ActionExecutor` trait surface.
- **If `symbi up` / `symbi run` denies every tool call after upgrade**, that is expected: wire a real policy backend (`CedarPolicyGate`, `OpaPolicyGateBridge`, or a custom `ReasoningPolicyGate`), or opt into permissive mode for local development via `--insecure-allow-all` / `SYMBI_INSECURE_ALLOW_ALL=1`.
- **Operators who issued API keys before the `keyid.secret` format** should re-issue all keys in the new format and set `SYMBI_REJECT_LEGACY_API_KEYS=1`. The legacy O(n) scan path will be removed in the next minor release.
- **JWT verifier**: tokens without `aud` are rejected unconditionally; remove `SYMBIONT_ALLOW_NO_JWT_AUDIENCE` from any environment file. RSA-signed JWTs are refused on every path under operator control.
- **`docker-compose.test.yml`** now requires explicit `SYMBIONT_API_TOKEN` and `VM_HOST` env vars and binds to `127.0.0.1`. See `.env.example`.
- **`native-sandbox` Cargo feature** fails to compile in release builds. The feature is intended only for local debugging — use the `docker`, `gvisor`, `firecracker`, or `e2b` runners in CI / staging / production.

### Crate versions
| Crate | Version |
|-------|---------|
| `symbi` | 1.14.0 |
| `symbi-runtime` | 1.14.0 |
| `symbi-dsl` | 1.14.0 |
| `repl-core` | 1.14.0 |
| `repl-cli` | 1.14.0 |
| `repl-proto` | 1.14.0 |
| `repl-lsp` | 1.14.0 |
| `symbi-shell` | 1.14.0 |
| `symbi-invis-strip` | 0.3.0 |
| `symbi-approval-relay` | 0.1.1 |
| `symbi-channel-adapter` | 0.1.3 (unchanged) |

## [1.13.0] - 2026-05-07

### Added
- **`symbi fmt`** — canonical formatter for `.symbi` source files. Reuses the tree-sitter parse tree from `symbi-dsl` to emit a stable canonical layout (4-space indent, single blank line between top-level items, trailing commas in metadata blocks, normalised spacing around `:`, `=`, `->`, `,`). Modes: rewrite-in-place by default; `--check` exits with code 2 if changes are needed (CI gate); `--stdin` reads from stdin and writes formatted output to stdout for editor integration. The formatter only emits output when the source parses without syntax errors and otherwise leaves the file untouched. v1 covers `metadata`, `agent`, `capabilities`, and `with` blocks; other top-level constructs (policies, schedules, channels, memories, webhooks, free-standing functions) round-trip via trimmed verbatim source.
- **Tree-sitter grammar v2 for the Symbiont DSL** — covers the full surface used by every example agent in `agents/*.symbi` plus documented Symbiont features: `=` and `:` separators in metadata/capabilities/channel properties; array and record values; full expression precedence ladder (`||`, `&&`, `==`/`!=`/`in`, `<`/`>`/`<=`/`>=`, `+`/`-`/`*`/`/`/`%`, unary `!`/`not`/`-`, postfix `.`/`(...)`/`[...]`); type literals (`Foo { k: v }`) and bare records with both identifier and string keys; lambdas (`x => expr`); vault URLs (`vault://...`); statements (`for in`, `match`, `try`/`catch`, assignment, compound assignment, `let`/`return`); block tail expressions; multi-arg generics (`Map<K, V>`, `Result<T, E>`); `if let Pattern(...) = expr { ... }` destructuring; named arguments accept `=` or `:`; underscore separators in numeric literals (`100_000_000`).
- **Tolerant formatter fallback** — `format_source` now returns the input unchanged on any parse error rather than failing, so `symbi fmt` degrades gracefully on novel grammar surfaces while a follow-up grammar bump catches up.
- **LLM API keys via `SecretStore`**: `CloudInferenceProvider` and `LlmClient` now accept an optional `Arc<dyn SecretStore + Send + Sync>` (HashiCorp Vault, OpenBao, or the file-encrypted backend) for resolving provider API keys. Operators point at secret-store keys with new env vars (`OPENROUTER_API_KEY_REF`, `OPENAI_API_KEY_REF`, `ANTHROPIC_API_KEY_REF`); when the corresponding `*_REF` is set the value is fetched from the store, otherwise the existing `*_API_KEY` env var is used. On store miss/failure the loader falls back to the env var so dev and CI workflows are unaffected. New helper `secrets::resolve_secret_or_env(env_var, secret_key, store)` exposes the same logic for other call sites. New constructors `LlmClient::from_env_or_secrets(store)` and `CloudInferenceProvider::from_env_or_secrets(store)` (async); `from_env()` is unchanged. Side benefit: the cloud provider no longer re-reads `*_API_KEY` / `*_BASE_URL` from the env on every inference call.
- **ToolClad `agent_summary` arg type** — typestate fence for orchestrator-injection that prevents adversarial agent output from being repackaged into trusted orchestration arguments.
- **`symbi-invis-strip` 0.2.0 — INJECTION_MARKERS expanded** from tier1-v3 bypass forensics. Runtime tracks the new `symbi-invis-strip` version.

### Fixed
- **Slack signature timestamp overflow** (`crates/channel-adapter/src/adapters/slack/signature.rs`): the freshness check computed `(now - ts).abs()` on `i64`. When the fuzzer fed an adversarial timestamp at the i64 extremes (e.g. `i64::MAX`) the subtraction overflowed — debug builds panicked with `attempt to subtract with overflow`, **release builds wrapped silently and could let stale or future requests slip through the freshness check**. The delta is now computed in `i128` so adversarial timestamps near the i64 boundaries cannot escape the rejection. Surfaced by the `slack_signature_verification` fuzz target; the matching property check inside the harness was widened to keep the assertion truthful at the boundary. New regression test `extreme_timestamps_do_not_panic` covers `i64::MIN`, `i64::MAX`, and adjacent values.
- **`jsonwebtoken` v10 crypto backend**: pinned `rust_crypto` feature on `jsonwebtoken` in `crates/runtime` and `crates/channel-adapter`. The v10 release dropped a default backend and required exactly one of `rust_crypto` or `aws_lc_rs` to be enabled; without it, JWT verifier tests panicked at runtime. `rust_crypto` was selected because the workspace already depends on RustCrypto crates (`hmac`, `sha2`, `ecdsa`, `p256`) and avoids pulling in `aws-lc-sys`.
- **rustfmt drift** in `crates/runtime/src/toolclad/validator.rs` and `crates/symbi-invis-strip/src/lib.rs` (test bodies wrapping long inline strings).

### Editor / tooling ecosystem (separate repos, released this cycle)
- **[`tree-sitter-symbiont`](https://github.com/ThirdKeyAI/tree-sitter-symbiont) v0.1.0** — standalone tree-sitter grammar repo published to npm (`tree-sitter-symbiont`) and crates.io (`tree-sitter-symbiont`). Carries the v2 grammar, highlights query, Node and Rust bindings, and corpus tests.
- **[`vscode-symbiont`](https://github.com/ThirdKeyAI/vscode-symbiont) v0.1.0** — VS Code extension with a TextMate grammar covering the full keyword surface. `.vsix` published as a GitHub release asset; marketplace publish is a separate step.
- **[`symbiont-sdk-js`](https://github.com/ThirdKeyAI/symbiont-sdk-js) v1.13.0** — `symbi agent create` CLI now accepts `.symbi` files alongside `.json` and the legacy `.dsl`.

### Notes
- The `symbiont-sdk-python` SDK (currently v1.11.0) does not require a release in this cycle: the runtime HTTP API surface has not changed since v1.11.0 and the Python SDK does not read agent files from disk in a way that the canonical-extension change affects.

## [1.12.0] - 2026-04-29

### Added
- **Sandbox tier selection — all OSS** (PR #54): Operators now pick the host-isolation tier per agent via the DSL `with { sandbox = "tier1" | "gvisor" | "firecracker" }` block, or set a project default via `[sandbox] tier = "..."` in `symbiont.toml`. All three tiers — Docker, gVisor, and Firecracker — ship in the OSS runtime; gVisor and Firecracker are no longer Enterprise-gated. New runtime modules: `crates/runtime/src/sandbox/gvisor.rs` (delegates to Docker with the `runsc` runtime) and `crates/runtime/src/sandbox/firecracker.rs` (per-execution Firecracker microVM with operator-supplied kernel + rootfs).
- **`.symbi` canonical agent file extension** (PR #53): Agent files use `.symbi` going forward. `.dsl` continues to be recognized indefinitely for backward compatibility — no migration required. New helpers `dsl::is_symbi_file` and `dsl::strip_symbi_extension`. Scaffolding (`symbi init`, `symbi new`) now emits `.symbi`. The 14 example agents in `agents/` were renamed.
- **Tier 3 `symbi init` flags** (PR #55): `symbi init --sandbox tier3 --firecracker-kernel <PATH> --firecracker-rootfs <PATH>` validates both files exist before scaffolding `[sandbox.firecracker]` into `symbiont.toml`. New guide `docs/firecracker-setup.md` covers prerequisites, a quickstart recipe (prebuilt vmlinux + minimal Alpine rootfs), the in-VM init contract, transport patterns for `/work` (vsock vs. second block device), a hardening checklist, and troubleshooting.
- **`SecurityTier::Hosted` variant** (PR #56): E2B is no longer modeled as a peer of Tier 1/2/3 — it is a separate hosted-cloud backend with no on-host isolation. `E2B → SecurityTier::Hosted` sorts **below** `Tier1` for ordering, so policies requiring host isolation (`tier >= Tier1`) now correctly reject hosted execution. E2B remains opt-in only via DSL (`with { sandbox = "e2b" }`); it is intentionally not exposed as an `[sandbox] tier` value or a `--sandbox` flag.

### Changed
- **`symbi doctor`** now reports reachability of `runsc` and `firecracker` binaries in addition to `docker`.
- **Documentation** updated across English + 5 translations (zh-cn, es, pt, ja, de): `docs/security-model.md` rewritten with the three-tier ladder + hosted-execution sidebar, `docs/getting-started.md` documents `.symbi` and `tier3`, `docs/api-reference.md` notes `agents-md` reads `.symbi` first then `.dsl`, `docs/docker.md` and `docs/native-execution-guide.md` updated for the new file extension, `docs/http-input.md` clarifies on-demand LLM invocation reads both extensions.

### Migration notes
- No breaking changes. Existing `.dsl` files continue to work without modification.
- Operators using E2B should review any policies that relied on `E2B → SecurityTier::Tier1` parity — those policies will now correctly fail on hosted execution unless re-scoped.

## [1.11.0] - 2026-04-24

### Added
- **`symbi init` Docker ergonomics**: `init` now accepts `--dir <PATH>` for targeting a mounted volume from inside a container (`docker run -v $(pwd):/workspace ... init --dir /workspace`), generates a ready-to-run `docker-compose.yml` with correct volume mounts and env wiring, and writes a `.env` with a freshly generated `SYMBIONT_MASTER_KEY` (0600 perms) plus a safe-to-commit `.env.example`. Opt out with `--no-docker-compose`. `symbi up` in an empty directory now points the user at `symbi init` instead of silently starting with no agents. `init` is promoted to the first subcommand in `symbi --help`. See `docs/docker.md` for the new 2-command Docker quickstart.
- **`symbi shell` — interactive TUI**: New first-class subcommand providing a ratatui-based terminal UI for building, orchestrating, and operating agents. Inline viewport with live-streaming tool-call cards, async throbber during LLM calls, markdown + diff renderers, toggleable project-structure sidebar, agent-card widget, diff view, and ORGA-phase-colored trace timeline. Command registry with `/help`, `/clear`, `/quit`, `/dsl` toggle, `/model`, `/cost`, `/status`, input history, and session UUIDs. Agent lifecycle: `/agents`, `/debug`, `/stop`, `/pause`, `/destroy`. AI-assisted authoring: `/spawn`, `/policy`, `/tool`, `/behavior` (artifacts are persisted to disk). Orchestration: async orchestrator wired for conversational mode, `/audit` command wired to the ORGA journal, automatic context compaction with `/compact` and `/context`. Ops: `/deploy`, `/ask`, `/send`, `/memory`, `/run`, `/chain`, `/debate`, `/tools`, `/skills`, `/doctor`, `/logs`, `/new`. Remote attach: `/attach`, `/detach`, `/cron` over HTTP; `/channels` via remote attach; `/secrets` via local encrypted store. Session persistence: `/snapshot`, `/resume`, `/export`. Fuzzy `@mention` + `/command` completion with grouped popup, auto-trigger on `/` and `@`, arrow navigation, `@path` completion, DSL-aware completion, in-process DSL evaluation in `/dsl` mode. `/init` with deterministic profiles and conversational mode. Tree-sitter syntax highlighting for the Symbiont DSL plus Cedar and ToolClad. Artifact validation pipeline: constraint loader, DSL validator, Cedar and ToolClad validators. Theme system, OSC-8 hyperlinks, resize handling, transient-retry, Zellij detection with inline-viewport warning, `--yes`, `--profile`.
- **Agent deployment stack**: `/deploy local` via Docker with a hardened sandbox runner, `/deploy cloudrun` for Google Cloud Run (OSS single-agent), and `/deploy aws` for AWS App Runner (OSS single-agent).
- **Cross-instance agent messaging**: `RemoteCommunicationBus` with HTTP messaging endpoints wired into `RuntimeBridge`'s default context. Cron + heartbeat architecture documented in the spec.
- **`symbi-approval-relay` crate**: Dual-channel human approval relay.
- **`symbi schemapin` and `symbi policy` CLI subcommands**.
- **`symbi-invis-strip` crate**: Zero-dependency Unicode invisible-stripping helper (ASCII C0/DEL, C1, zero-width, bidi overrides, word-joiner/invisible-operator block, BOM, variation selectors, Unicode Tag block, supplementary variation selectors). Opt-in `sanitize_field_with_markup` variant additionally strips `<!-- ... -->` HTML comments and triple-backtick fenced blocks for surfaces where renderer-hidden markup has no legitimate use.
- **Cedar policy linter** (`.github/scripts/lint-cedar-policies.py`): Detects homoglyph identifiers and invisible control chars in `.cedar` files. Wired to the repo pre-commit hook and CI test job.
- **AgentPin fully wired; SchemaPin enforcement hardened**.
- **`symbi-e2e` end-to-end test crate**: Covers AgentPin messaging, API auth scope, cross-runtime bus, Docker volumes, messaging ingress, rate limit, and webhook signature verification.
- **Opt-in OpenRouter app attribution**: Runtime now sets the OpenRouter app-name headers when enabled.
- **`symbi repl` shim subcommand** forwards to the `repl-cli` binary (mirrors the existing `symbi shell` shim) so the command every docs page has referenced is now a first-class subcommand rather than a separately-built binary.

### Changed
- **OSS vs Enterprise licensing**: Documented in the spec and plan.
- **Docs rewrite**: `docs/index.md`, `docs/getting-started.md`, `docs/docker.md` lead with a 2-command Docker init flow. New `docs/symbi-shell.md` covers the Beta interactive TUI end-to-end. `docs/repl-guide.md` cross-links to the shell. `docs/api-reference.md` gains a `CLI subcommands` section covering `symbi schemapin`, `symbi policy`, and `symbi agents-md`. `docs/runtime-architecture.md` gains a `Cross-instance agent messaging` subsection. `docs/security-model.md` gains `Invisible-Character Sanitization (symbi-invis-strip)`, `Cedar Policy Linter`, and `Human Approval Relay (symbi-approval-relay)` sections. All five translations (zh-cn, es, pt, ja, de) synced.
- **Staleness sweep**: Fixed broken copy-paste commands across all language variants — `symbiont-runtime` → `symbi-runtime` package name, rewrote the Runtime HTTP API quickstart to use `symbi up --http-bind 0.0.0.0` + `$SYMBI_HTTP_TOKEN` (not the non-existent `symbiont-runtime --http-api`), `docker build -f runtime/Dockerfile .` → `docker build .`, and `symbi-runtime = { version = "1.6" }` snippet → `"1.11"`. Documented the previously-undocumented `symbi new` templates (`webhook-min`, `webscraper-agent`, `slm-first`, `rag-lite`) and the `OPENROUTER_REFERER` / `OPENROUTER_TITLE` env vars.
- **`/attach` scheme policy**: Documentation clarified that `/attach` accepts HTTP **or** HTTPS; `https://` is required for any remote or production target.

### Fixed
- `symbi-shell`: `/spawn`, `/policy`, `/tool`, `/behavior` now actually persist their artifacts; Enter submits on first press even when the completion popup is visible; content scroll fix with all warnings eliminated; batched UX fixes.
- CI: Unblocked minimal build and Docker build, added 4 missing fuzz targets, normalised `cargo fmt` across the workspace, silenced `approx_constant` lint, fixed three release-workflow + test issues exposed by v1.10.0.
- OSS sync: Include `tests/e2e` workspace member in the OSS allowlist and Docker context.

### Security
- **2026-04-18 audit remediation**: Closed H-2/H-3/H-4 (reasoning policy gate, SchemaPin SSRF/TLS, parallel-cap enforcement). Hardened medium-severity findings (M-2..M-11 subset) and low-severity findings (L-1, L-3, L-5, L-6).
- **SystemTime overflow DoS** in the remote envelope parser fixed; Docker proto dependencies and fuzz-target tokio runtime aligned.
- **Agent scope enforcement**: Applied to every `/api/v1` agent, schedule, and channel route.
- **Bus signature verification** enforced; ToolClad custom parsers gated.
- **4 new fuzz targets** for the messaging attack surface.
- **Dependency CVE patches**; remote-bus env var unified; env-touching tests serialised to prevent cross-test interference.

## [1.10.0] - 2026-04-13

### Added
- **HTTP Input LLM invocation with ToolClad**: When the target agent is not `Running` on the communication bus, the webhook handler now falls back to an on-demand LLM invocation path that runs an ORGA-style tool-calling loop against ToolClad manifests. Tools execute on a blocking thread pool with a 120-second per-tool timeout. Duplicate `(tool, input)` pairs within a single iteration are deduplicated. Provider auto-detected from `OPENROUTER_API_KEY`, `OPENAI_API_KEY`, or `ANTHROPIC_API_KEY`.
- **Normalized LLM tool-calling client**: `LlmClient::chat_with_tools` returns a unified content-block shape across Anthropic (native `tool_use`) and OpenAI/OpenRouter (function calling normalized to the same format).
- **Webhook response metadata**: LLM-invoked responses include `response`, `tool_runs`, `model`, `provider`, `latency_ms`, and `status: completed`.

### Fixed
- **HTTP Input: agent state check before communication bus dispatch**: `invoke_agent` now verifies the target agent is in the `Running` state via `scheduler.get_agent_status()` before sending a message. Previously `send_message` returned `Ok` for unregistered agents and delivery failed silently, producing a false `"execution_started"` response.
- **HTTP Input: UTF-8 safe string truncation**: Tool output previews and caller-supplied `system_prompt` values are truncated on UTF-8 character boundaries to prevent panics on multi-byte output.
- **HTTP Input: system_prompt length cap**: Caller-supplied `system_prompt` is now capped at 4096 bytes and logged; remains a prompt-injection surface when exposed to untrusted callers.

## [1.9.1] - 2026-04-01

### Changed
- **LanceDB is now an optional build feature**: The `lancedb`, `arrow-array`, and `arrow-schema` dependencies are gated behind the `vector-lancedb` feature flag. LanceDB remains in the default feature set so existing builds are unaffected. Build without vector backends using `--no-default-features` for lighter binaries.

### Fixed
- **README restructured**: Tighter positioning as "policy-governed agent runtime", trimmed capabilities table, simplified DSL example, softened benchmark claims, clarified Community/Enterprise editions
- **Documentation alignment**: Docs index, SECURITY.md support matrix, Dockerfile port comments, and all translations updated to match
- **Version consistency**: Fixed Rust version mismatch (1.88 → 1.82) across all docs and READMEs
- **Dead link**: Removed enterprise/README.md reference from public READMEs
- **Speculative docs**: Removed planned Risk Assessment Algorithm sections from security-model and runtime-architecture docs

## [1.9.0] - 2026-03-29

### Added
- **ToolClad runtime integration**: Manifest loading, argument validation, and command execution for declarative tool contracts
- **ToolClad extended types**: Output parsers, custom types, schema validation, and tools init
- **ToolClad session and browser mode**: SessionExecutor and BrowserExecutor support for ToolClad v0.4.0+ spec
- **HTTP backend and MCP proxy backend**: ToolClad backends with secrets injection
- **`symbi tools` CLI**: Scope enforcement, Cedar policy generation, and hot-reload file watcher
- **ToolClad manifests**: Built-in tool contracts for whois, nmap, dig, and curl
- **W3C traceparent propagation**: OpenTelemetry distributed trace context across agent boundaries with integration tests
- **Production readiness**: Bounded channels, health probes, secrets TTL, Cedar reload, audit export, and rate limiting
- **A2UI v0.2.0**: Updated Agent-to-UI interface for Symbiont v1.9.0 compatibility

### Changed
- **BrowserDef v0.5.1**: Add connect, extract_mode, and default engine to CDP configuration

### Fixed
- **Critical security fixes**: DoS vector mitigation, JWT validation hardening, environment variable leakage prevention, sandbox guard improvements
- **Concurrency and resource exhaustion**: Address priority queue, Composio auth, and vector DB allocation issues
- **Memory efficiency**: Resource exhaustion and memory efficiency review improvements
- **Documentation accuracy**: Fix 6 documentation accuracy issues from external review
- **Fuzz workflow**: ComposioError variant, unused imports, cfg-gated vars

### Crate Versions
| Crate | Version |
|-------|---------|
| `symbi` | 1.9.0 |
| `symbi-dsl` | 1.9.0 |
| `symbi-runtime` | 1.9.0 |
| `symbi-channel-adapter` | 0.1.2 |
| `repl-core` | 1.9.0 |
| `repl-proto` | 1.9.0 |
| `repl-cli` | 1.9.0 |
| `repl-lsp` | 1.9.0 |

## [1.8.1] - 2026-03-16

### Added
- **`symbi run` command**: Execute any agent directly from the CLI without starting the full runtime
- **Hash comments**: Support `#` line comments in DSL files

### Fixed
- **Default Anthropic model name**: Corrected default model identifier
- **Agent names in API list**: Proper name display in agent listing endpoint
- **Usability improvements**: Auth clarity, cedar flag docs, auto-routing, rust-version alignment
- **Formatting**: cargo fmt compliance

### Crate Versions
| Crate | Version |
|-------|---------|
| `symbi` | 1.8.1 |
| `symbi-dsl` | 1.8.1 |
| `symbi-runtime` | 1.8.1 |
| `symbi-channel-adapter` | 0.1.2 |
| `repl-core` | 1.8.1 |
| `repl-proto` | 1.8.1 |
| `repl-cli` | 1.8.1 |
| `repl-lsp` | 1.8.1 |

## [1.8.0] - 2026-03-13

### Added
- **`symbi init` command**: Interactive project scaffolding with profile-based templates (minimal, assistant, dev-agent, multi-agent)
- **Agent catalog**: Built-in catalog with list and import for pre-built governed agents
- **Inter-agent communication bus**: CommunicationBus with policy evaluation for all builtins (`ask`, `delegate`, `send_to`, `parallel`, `race`)
- **CommunicationPolicyGate**: Cedar-style rule enforcement for inter-agent calls with priority-based evaluation and hard deny

### Changed
- **CI workflow**: Replace arduino/setup-protoc with native package managers (Node.js 20 deprecation)

### Crate Versions
| Crate | Version |
|-------|---------|
| `symbi` | 1.8.0 |
| `symbi-dsl` | 1.8.0 |
| `symbi-runtime` | 1.8.0 |
| `symbi-channel-adapter` | 0.1.2 |
| `repl-core` | 1.8.0 |
| `repl-proto` | 1.8.0 |
| `repl-cli` | 1.8.0 |
| `repl-lsp` | 1.8.0 |

## [1.7.1] - 2026-03-11

### Added
- **AI Assistant Plugin docs**: Document symbi-claude-code and symbi-gemini-cli governance plugins in README, getting-started, and index docs
- **SchemaPin discovery JSON**: Support SchemaPin discovery JSON format in `fetch_public_key`
- **Cosign binary signing**: Release workflow now signs binaries with cosign

### Changed
- **Drop Intel macOS builds**: Remove x86_64-apple-darwin target from release workflow; install script provides source/Homebrew guidance
- **Cross-build optimization**: Use thin LTO and 4 codegen units for cross builds to avoid OOM during linking
- **README images**: Use absolute GitHub URLs for logo images

### Fixed
- **Release workflow**: Multiple fixes for cross-compilation (protoc in cross container, vcpkg OpenSSL on Windows, NASM for Windows builds)
- **Publish workflow**: Improved reliability for crates.io publishing

### Crate Versions
| Crate | Version |
|-------|---------|
| `symbi` | 1.7.1 |
| `symbi-dsl` | 1.7.1 |
| `symbi-runtime` | 1.7.1 |
| `symbi-channel-adapter` | 0.1.2 |
| `repl-core` | 1.7.1 |
| `repl-proto` | 1.7.1 |
| `repl-cli` | 1.7.1 |
| `repl-lsp` | 1.7.1 |

## [1.7.0] - 2026-03-08

### Added

#### Standalone Agent SDK (Phase 1)
- **`symbi_runtime::prelude`**: One-import module for standalone agent development — re-exports reasoning loop, executors, providers, policy gates, and types
- **`ReasoningLoopRunner::builder()`**: Typestate builder pattern with compile-time enforcement of required fields (provider → executor → build)
- **`ToolFilterPolicyGate`**: Tool-name whitelisting gate — restricts which tools an agent can invoke without requiring full Cedar policies
- **`tool_definitions()` on `ActionExecutor` trait**: Enables executors to self-describe available tools for LLM function-calling
- **`cloud-llm` and `standalone-agent` feature flags**: Lighter builds for agents that don't need the full runtime

#### External Agent Integration (Phase 2)
- **External execution mode**: New `ExecutionMode::External` for agents running outside the coordinator
- **`Unreachable` agent state**: Detects when external agents stop sending heartbeats
- **Heartbeat and push-event HTTP endpoints**: `/agents/{id}/heartbeat` and `/agents/{id}/events` for external agent liveness and event reporting
- **Scheduler support**: External agents register with the scheduler but skip the execution queue — coordinator tracks their status without managing their lifecycle
- **Extended `CreateAgentRequest`**: DSL field now optional for external agents; `AgentStatusResponse` includes new fields for external agent metadata

#### Advanced Reasoning Primitives (`orga-adaptive` feature)
- **Tool profiling**: Runtime performance tracking per tool behind feature gate
- **Step iteration**: Per-step iteration controls for reasoning loop
- **Pre-hydration**: Context pre-loading before reasoning loop execution
- **Scoped knowledge bridge**: Directory and scope-based knowledge routing

#### Pre-Built Binary Releases
- **`vendored-openssl` feature**: Static OpenSSL linking for portable binary distribution
- **Release workflow**: GitHub Actions cross-compilation for 5 targets (linux x86_64/aarch64, macOS x86_64/aarch64, Windows x86_64)
- **SHA256 checksum verification**: Install script verifies binary integrity
- **Homebrew tap**: `brew tap thirdkeyai/tap && brew install symbi`
- **Cross.toml**: aarch64-linux cross-compilation configuration

#### Coordinator Chat
- **WebSocket-based coordinator chat panel**: Real-time agent interaction with Markdown rendering and thinking indicators
- **`ComposioToolExecutor`**: Integration with Composio MCP for external tool execution
- **Observation `call_id` tracking**: Proper correlation of tool calls to observations

### Fixed
- **Context test isolation**: Tests use isolated temp dirs to prevent cross-test interference from shared filesystem state
- **Reasoning loop robustness**: Token estimation, context management, and Anthropic protocol compliance improvements
- **Formatting**: Fixed `cargo fmt` issues in context_manager, conversation, and phases modules
- **Production safety**: Fixed path traversal, panic-on-unwrap, and potential secret leaks
- **Async I/O**: Replaced blocking `std::fs` calls with async equivalents in async contexts

### Changed
- **Feature flag rename**: `symbi-dev` → `orga-adaptive` for advanced reasoning primitives
- **Apache 2.0 license**: Project relicensed from MIT to Apache 2.0
- **Copyright update**: 2024-2026 Jascha Wanger / ThirdKey AI

### Crate Versions
| Crate | Version |
|-------|---------|
| `symbi` | 1.7.0 |
| `symbi-dsl` | 1.7.0 |
| `symbi-runtime` | 1.7.0 |
| `symbi-channel-adapter` | 0.1.2 |
| `repl-core` | 1.7.0 |
| `repl-proto` | 1.7.0 |
| `repl-cli` | 1.7.0 |
| `repl-lsp` | 1.7.0 |

## [1.6.1] - 2026-02-27

### Fixed
- **qdrant-client version pin**: Pin `qdrant-client` to `>=1.14.0, <1.16.0` to prevent API breakage from v1.16+ (fields added to `CreateCollection`, `UpsertPoints`, `DeletePoints`, `CreateFieldIndexCollection`)

### Crate Versions
| Crate | Version |
|-------|---------|
| `symbi` | 1.6.1 |
| `symbi-dsl` | 1.6.1 |
| `symbi-runtime` | 1.6.1 |
| `symbi-channel-adapter` | 0.1.1 |
| `repl-core` | 1.6.1 |
| `repl-proto` | 1.6.1 |
| `repl-cli` | 1.6.1 |
| `repl-lsp` | 1.6.1 |

## [1.6.0] - 2026-02-27 [YANKED]

> **Yanked from crates.io**: All 7 crates at v1.6.0 have been yanked due to a
> `qdrant-client` semver breakage that caused `cargo install` to fail. Use v1.6.1 instead.

### Added

#### ClawHavoc Scanner Expansion
- **30 new detection rules** across 7 attack categories: reverse shells (7 rules), credential harvesting (6), network exfiltration (3), process injection (4), privilege escalation (5), symlink/path traversal (2), downloader chains (3)
- **5-level severity model**: Critical, High, Medium, Warning, Info — scans fail on Critical or High findings (previously only Critical)
- **`AllowedExecutablesOnly` custom rule type**: Whitelist-based executable filtering for strict sandboxed environments

#### Agent Registry & Lifecycle
- **Persistent `AgentRegistry`**: Store and retrieve agent metadata with delete and re-execute lifecycle support

#### AGENTS.md Support
- **Full bidirectional AGENTS.md**: Generate and parse agent manifest files for ecosystem interoperability

#### Performance Verification
- **Benchmarked performance claims**: Policy evaluation <1ms, ECDSA P-256 <5ms, SchemaPin verification <5ms, 10k agent scheduling <2% CPU overhead
- **Debug/release threshold split**: Relaxed thresholds for debug builds (unoptimized crypto) while preserving real claims for release

#### Fuzzing Expansion
- **6 new fuzz targets**: `dsl_evaluator`, `mattermost_signature_verification`, `crypto_roundtrip`, `webhook_verify_generic`, `api_key_store`, `policy_evaluation` — total now 18 targets

#### Agentic Reasoning Loop (Phases 1–5)
- **Typestate-enforced ORGA cycle**: Observe-Reason-Gate-Act loop with compile-time phase transition safety (`AgentLoop<Reasoning>` → `PolicyCheck` → `ToolDispatching` → `Observing`). Invalid transitions are caught at compile time via zero-sized type markers
- **Unified inference providers**: `InferenceProvider` trait with `CloudInferenceProvider` (OpenRouter, OpenAI, Anthropic) and local SLM support. Model auto-detection from `OPENROUTER_API_KEY` / `OPENROUTER_MODEL` environment variables
- **Policy-gated reasoning**: Every proposed action evaluated by `ReasoningPolicyGate` before execution — deny, allow, or modify. Cedar policy engine integration via `CedarGate`
- **Action executor with circuit breakers**: Parallel tool dispatch via `FuturesUnordered`, per-tool timeouts, and `CircuitBreakerRegistry` with configurable failure thresholds and recovery windows
- **Durable execution journal**: `BufferedJournal` with sequenced `JournalEntry` events for loop replay and debugging. Replaces `NoOpJournal`
- **Human-in-the-loop critic**: `HumanCritic` integration for approval workflows within the reasoning loop
- **Multi-agent patterns**: `AgentRegistry` for persistent agent metadata, `Saga` pattern for multi-step distributed operations with checkpoints
- **Structured output validation**: `OutputSchema` + `ValidationPipeline` for schema-validated LLM responses
- **Context token budget enforcement**: In-loop `ContextManager` with sliding window, observation masking, and anchored summary strategies
- **DSL reasoning builtins**: `reason`, `llm_call`, `parse_json`, `tool_call`, and `delegate` builtins wired into the REPL
- **Observability**: OpenTelemetry tracing spans (`tracing_spans`), reasoning loop metrics (`metrics`), and phase scheduling (`scheduler`)
- **Live integration tests**: Full loop tests with real LLM inference via OpenRouter

#### Knowledge-Reasoning Bridge
- **`KnowledgeBridge`**: Opt-in bridge between `context::ContextManager` (agent memory/knowledge) and the reasoning loop. Configurable via `KnowledgeConfig` (max items, relevance threshold, auto-persist)
- **Context injection**: Retrieves relevant knowledge via `query_context()` + `search_knowledge()` and injects as a replaceable system message before each reasoning step
- **`recall_knowledge` tool**: LLM-callable tool that searches the agent's knowledge base with configurable result limits
- **`store_knowledge` tool**: LLM-callable tool that stores new facts (subject/predicate/object triples) into the agent's knowledge base
- **`KnowledgeAwareExecutor`**: Wraps the inner `ActionExecutor`, intercepts knowledge tool calls locally, delegates all others to the real executor
- **Post-loop persistence**: Automatically stores conversation learnings as episodic memory after loop completion (when `auto_persist` is enabled)
- **Backward compatible**: `ReasoningLoopRunner` works identically without a knowledge bridge (`knowledge_bridge: None`)

#### Infrastructure
- **Docker build optimization**: cargo-chef caching, split CI/release build profiles, nproc-based parallelism auto-detection
- **v1.6.0 roadmap**: Agent discovery, remote transport, and DSL A2A primitives planned across 5 phases

### Fixed
- **cargo-chef cook**: Create stub for `[[example]]` entries not handled by cargo-chef
- **ECDSA benchmark threshold**: Debug builds no longer fail due to unoptimized crypto exceeding release-only 5ms threshold
- **SchemaPin verification threshold**: Same debug/release split applied to pinned-key verification benchmark

### Crate Versions
| Crate | Version |
|-------|---------|
| `symbi` | 1.6.0 |
| `symbi-dsl` | 1.6.0 |
| `symbi-runtime` | 1.6.0 |
| `symbi-channel-adapter` | 0.1.1 |
| `repl-core` | 1.6.0 |
| `repl-proto` | 1.6.0 |
| `repl-cli` | 1.6.0 |
| `repl-lsp` | 1.6.0 |

## [1.5.0] - 2026-02-22

### Added

#### LanceDB Embedded Vector Backend
- **`VectorDb` trait abstraction**: Backend-agnostic async trait (`initialize`, `store`, `store_batch`, `search`, `delete`, `count`, `drop_collection`, `health_check`) with unified `VectorSearchResult` and typed `VectorDbError`
- **LanceDB as default embedded backend**: Zero-config vector search using Arrow-based `lancedb` crate — no Docker, no external services required. Default data path: `./data/vector_db/`
- **Qdrant moved to optional backend**: Existing Qdrant support preserved behind `vector-qdrant` feature flag (`qdrant-client` dep gated on `#[cfg(feature = "vector-qdrant")]`)
- **Backend factory**: `resolve_vector_config()` and `create_vector_backend()` select backend via `SYMBIONT_VECTOR_BACKEND` env var, config file, or default to LanceDB
- **Consumer updates**: `StandardRAGEngine` and `StandardContextManager` now accept `Arc<dyn VectorDb>` instead of concrete `QdrantClientWrapper`

#### Context Compaction Pipeline
- **`TokenCounter` trait**: Pluggable token counting with `TiktokenCounter` (model-aware via `tiktoken-rs`) and `HeuristicTokenCounter` fallback
- **`create_token_counter` factory**: Tiered resolution — tiktoken for known models, heuristic for unknown
- **Tier 1 Summarize**: LLM-driven condensation of oldest conversation items when context exceeds threshold
- **Tier 4 Truncate**: Drop oldest conversation items as last-resort when budget is critically exceeded
- **Enterprise tier stubs**: Tier 2 (episodic compression) and Tier 3 (archive to memory) gated behind `enterprise-compaction` feature
- **`select_tier` pipeline orchestrator**: Evaluates tiers in order, returns first applicable `CompactionResult`
- **`check_and_compact` integration**: Wired into `StandardContextManager` for automatic compaction on context operations
- **`CompactionMetrics`**: Token counts and tier usage exposed in runtime metrics snapshot

#### Composio MCP Integration
- **Feature-gated `composio` module**: SSE-based connection to Composio MCP server for external tool access (uses existing `reqwest` dependency)

#### Security Hardening
- **Structure-aware fuzz targets**: 5 new fuzz targets for DSL parsing, SSE/JSON-RPC protocol, SchemaPin verification, Slack signature validation, and TOFU key substitution
- **API middleware hardening**: Trusted proxy configuration, fail-closed rate limiting, deprecated static token auth
- **Audit TOCTOU fix**: Eliminated time-of-check/time-of-use race in audit trail writes
- **Vault secret heuristic**: Improved detection of secret values in Vault backend responses

### Changed
- Default vector backend is now LanceDB (previously Qdrant was required)
- Docker Compose examples no longer include Qdrant by default
- Development setup no longer requires `docker-compose up -d qdrant`
- **`RoutingStatistics`**: Replaced `Arc<RwLock<RoutingStatistics>>` with lock-free `AtomicU64` counters — eliminates write-lock contention on every routed request
- **`SlmExecutor` trait**: Extracted from inline mock — enables dependency injection for SLM execution
- **`LLMClient` trait + `LLMClientPool`**: Public trait and registry pattern replace hardcoded `MockLLMClient` — empty pool by default, consumers call `register()`
- **Fallback tracking**: Consolidated duplicate fallback counting into single `fallback_to_llm` helper
- **Relaxed `base64ct` pin**: Changed from `=1.6.0` to `^1` to allow compatible upgrades

### Removed
- **`SchemaPinCliWrapper`**: Deleted legacy Go CLI binary wrapper (516 lines) — native Rust `schemapin` crate handles all operations
- **`ConfidenceMonitor` stub**: Removed dead `ConfidenceConfig`, `ConfidenceStatistics`, and `ConfidenceMonitor` types — trait + `NoOpConfidenceMonitor` retained
- **`MockLLMClient` from public API**: Moved behind `#[cfg(test)]` — use `LLMClientPool::register()` for production clients
- **`execute_slm_mock`**: Deleted — replaced by `SlmExecutor` trait injection
- **Enterprise dead code**: Removed commented-out enterprise module stubs and unused re-exports from OSS build

### Crate Versions
| Crate | Version |
|-------|---------|
| `symbi` | 1.5.0 |
| `symbi-dsl` | 1.5.0 |
| `symbi-runtime` | 1.5.0 |
| `symbi-channel-adapter` | 0.1.1 |
| `repl-core` | 1.5.0 |
| `repl-proto` | 1.5.0 |
| `repl-cli` | 1.5.0 |
| `repl-lsp` | 1.5.0 |

## [1.4.0] - 2026-02-16

### Added

#### HTTP Input Security Hardening
- **Loopback-only default binding**: `bind_address` defaults to `127.0.0.1` instead of `0.0.0.0`
- **Explicit CORS origin allow-lists**: Replaced `cors_enabled` boolean with `cors_origins: Vec<String>`
- **JWT EdDSA validation**: Full Ed25519 public key loading and JWT verification in auth middleware
- **Health endpoint separation**: `/health` exempt from authentication for load balancers
- **PathPrefix route matching**: Implement `RouteMatch::PathPrefix` in HTTP input routing
- **Runtime agent execution**: Replace `invoke_agent` stub with real runtime dispatch

#### Persistent Memory (`MarkdownMemoryStore`)
- **Markdown-backed agent memory** implementing `ContextPersistence` trait
  - Facts, Procedures, and Learned Patterns sections in `memory.md`
  - Daily log append with timestamped entries
  - Retention-based compaction with configurable max age
- **DSL `memory` block**: Declarative memory configuration in agent definitions
  - `store`: Storage format (`markdown`)
  - `path`: File path for memory persistence
  - `retention`: Duration-based retention (`90d`, `6months`, etc.) via `humantime`
  - `compact_after`: Compaction threshold
- **REPL `:memory` command**: Inspect, compact, and purge agent memory at runtime

#### Webhook DX (`SignatureVerifier`)
- **`SignatureVerifier` trait** with two implementations:
  - `HmacVerifier`: HMAC-SHA256 with constant-time comparison via `subtle` crate
  - `JwtVerifier`: HS256 JWT token verification
- **`WebhookProvider` presets**: GitHub, Stripe, Slack, Custom — each maps provider name to correct header and signing scheme
- **DSL `webhook` block**: Declarative webhook endpoint configuration
  - `provider`: Provider preset name
  - `secret`: Secret key or environment variable reference (`$ENV_VAR`)
  - `path`: HTTP endpoint path
  - `filter`: Event type filtering
- **Wired into `HttpInputServer`**: Pre-handler signature verification on raw `Bytes` before JSON parsing. Returns 401 on failure, 400 on bad JSON.
- **REPL `:webhook` command**: List configured webhook endpoints

#### Skill Scanning (ClawHavoc)
- **`SkillScanner`** with 10 built-in defense rules for detecting malicious patterns in agent skills:
  - `pipe-to-shell` (Critical): `curl ... | sh`
  - `wget-pipe-to-shell` (Critical): `wget ... | sh`
  - `env-file-reference` (Warning): References to `.env` files
  - `soul-md-modification` (Critical): Attempts to rewrite `SOUL.md`
  - `memory-md-modification` (Critical): Attempts to rewrite `MEMORY.md`
  - `eval-with-fetch` (Critical): `eval()` + network fetch
  - `fetch-with-eval` (Critical): Network fetch + `eval()`
  - `base64-decode-exec` (Critical): Base64 decode piped to shell
  - `rm-rf-pattern` (Critical): `rm -rf /`
  - `chmod-777` (Warning): World-writable permissions
- **Automatic scanning on skill load**: Every text file in the skill directory scanned line-by-line
- **Custom rules**: Add domain-specific regex patterns alongside ClawHavoc defaults
- **SchemaPin integration**: Skills are both signature-verified and content-scanned

#### Metrics & Telemetry
- **`FileMetricsExporter`**: Atomic JSON file writes (tempfile + rename) for metric snapshots
- **`OtlpExporter`**: Send metrics to any OpenTelemetry-compatible endpoint via gRPC or HTTP (behind `metrics` feature flag)
- **`CompositeExporter`**: Fan-out to multiple backends simultaneously; individual failures logged but don't block others
- **`MetricsCollector`**: Background thread for periodic snapshot collection from scheduler, task manager, load balancer, and system resources
- **`/api/v1/metrics` endpoint**: Full snapshot covering job counts, task queue depths, worker utilization, CPU, and memory usage

#### DSL Parser Fixes
- **Bare identifier in `value` rule**: `store markdown`, `provider github` now parse correctly
- **Short-form duration literals**: `90d`, `6m`, `1y` alongside existing `90.seconds` form
- **Conflict resolution**: `conflicts` declaration for `expression`/`value` ambiguity

### SDK Parity (v0.6.0)

Both SDKs ship at v0.6.0 with full feature parity:

- **Python SDK** ([PyPI](https://pypi.org/project/symbiont-sdk/0.6.0/)): `MarkdownMemoryStore`, `HmacVerifier`, `JwtVerifier`, `WebhookProvider`, `SkillScanner`, `SkillLoader` with SchemaPin integration, `MetricsClient`, `FileMetricsExporter`, `CompositeExporter` — 120 tests passing
- **JavaScript SDK** ([npm](https://www.npmjs.com/package/symbiont-sdk-js)): `MarkdownMemoryStore`, `HmacVerifier`, `JwtVerifier`, `WebhookProvider`, `SkillScanner` with all 10 ClawHavoc rules, `MetricsApiClient`, `FileMetricsExporter` — 1,037 tests passing

### Crate Versions
| Crate | Version |
|-------|---------|
| `symbi` | 1.4.0 |
| `symbi-dsl` | 1.4.0 |
| `symbi-runtime` | 1.4.0 |
| `symbi-channel-adapter` | 0.1.1 |
| `repl-core` | 1.4.0 |
| `repl-proto` | 1.4.0 |
| `repl-cli` | 1.4.0 |
| `repl-lsp` | 1.4.0 |

## [1.1.0] - 2026-02-12

### Added

#### Security Hardening v2 (symbi-runtime)
- **Per-agent API key authentication** with Argon2 hashing and file-backed key store
- **Per-IP rate limiting middleware** wired into HTTP router (governor, 100 req/min)
- **Schema-driven argument redaction** via `sensitive_params` on MCP tools
- **File locking for secret store** reads (fd-lock shared read locks)
- **Safe sandbox defaults**: empty `allowed_executables`, shell warnings

#### DSL Improvements (symbi-dsl)
- **Structured `DslDiagnostic` type** replacing println-based error reporting
- **Humantime-based timeout parsing** with backward-compatible `.seconds` suffix

#### symbi-a2ui (experimental/alpha)
- New Lit-based admin UI for fleet management, compliance dashboards, and audit trail viewing
- Not published to npm — private, experimental

### Fixed
- **Teams Auth** (symbi-channel-adapter): Migrated to jsonwebtoken v10 API with proper claim validation

### Crate Versions
| Crate | Version |
|-------|---------|
| `symbi` | 1.1.0 |
| `symbi-dsl` | 1.1.0 |
| `symbi-runtime` | 1.1.0 |
| `symbi-channel-adapter` | 0.1.1 |
| `repl-core` | 1.0.1 |

## [1.0.1] - 2026-02-11

### Added

#### AgentPin Integration
- **DiscoveryMode Resolver Dispatch**: Multi-strategy agent identity resolution
  - `StaticDocument`: Use a pre-loaded discovery document (offline/testing)
  - `WellKnown`: Fetch `.well-known/agent-identity.json` over HTTPS (default)
  - `DnsRecord`: DNS TXT record lookup (future)
  - Automatic fallback chain: Static → WellKnown → DnsRecord
- **agentpin 0.2.0**: Switched from local path dependency to crates.io release
  - Trust bundle support for fully offline verification
  - Enhanced discovery document validation

#### MCP Server
- **Real MCP Server**: Replaced stub with full MCP server over stdio using `rmcp` SDK
  - `symbi mcp` command now serves a proper MCP protocol endpoint
  - Tool registration, invocation, and result marshalling

#### Channel Adapters
- **Bidirectional Slack Adapter**: Real-time Slack integration (Phase 1)
  - Socket Mode for event streaming
  - Message sending and channel management
- **Teams & Mattermost Adapters**: Additional chat platform support
  - Microsoft Teams webhook and Bot Framework integration
  - Mattermost WebSocket and REST API integration
- **Channel Management REST API**: CRUD endpoints for channel configurations
- **Declarative `channel {}` Block**: DSL grammar support for channel definitions
- **Enterprise Channel Governance**: Policy enforcement for channel operations

#### Infrastructure
- **Release Documentation**: Added development guidelines and a release runbook.
- **ROADMAP.md**: v1.1.0+ release planning document

### Fixed
- **Docker Build Cache**: Fixed cleanup glob to include `libsymbi*` and `.fingerprint/symbi*` cached artifacts
- **Clippy**: Use `derive(Default)` for DiscoveryMode enum instead of manual impl
- **CI Tests**: Fixed all failing CI tests and runtime bugs
- **Compilation Warnings**: Resolved warnings, made Qdrant optional
- **Runtime Init**: Fixed auth header and model defaults for HTTP-only mode

### Changed
- **Docker Base Image**: Bumped Rust image to 1.88 for dependency compatibility
- **OSS Sync**: Hardened sync script with dry-run mode, interactive prompts, expanded safety checks

### Crate Versions
| Crate | Version |
|-------|---------|
| `symbi` | 1.0.1 |
| `symbi-dsl` | 1.0.1 |
| `symbi-runtime` | 1.0.2 |
| `repl-core` | 1.0.1 |

## [1.0.0] - 2026-02-07

### Added

#### 🎯 Production-Ready Scheduling (v1.0.0)
- **Session Isolation**: Per-run AgentContext with HeartbeatContextMode control
  - `EphemeralWithSummary`: Fresh context per iteration with summary carryover (default)
  - `SharedPersistent`: Persistent context across all iterations
  - `FullyEphemeral`: Stateless execution with no context carryover
  - Prevents unbounded memory growth in long-running heartbeat agents
- **Jitter Support**: Random 0-N second delay to prevent thundering herd
  - Configurable `max_jitter_seconds` in CronSchedulerConfig
  - Spreads job starts across time window when multiple jobs share a schedule
- **Per-Job Concurrency Guards**: Limit concurrent runs per job
  - `max_concurrent` field on CronJobDefinition
  - Prevents resource exhaustion from overlapping executions
  - Scheduler skips tick when job at max concurrency
- **Dead-Letter Queue**: Jobs exceeding max_retries move to DeadLetter status
  - Manual review and recovery workflow via CLI
  - Audit trail of failure patterns
  - `symbi cron reset <job-id>` to reactivate after fixing
- **CronMetrics Observability**: Comprehensive metrics collection
  - `runs_total`, `runs_succeeded`, `runs_failed` counters
  - `execution_duration_seconds` histogram
  - `in_flight_jobs` gauge
  - `dead_letter_total` counter
  - Prometheus-compatible export
- **CronSchedulerHealth Endpoint**: `/api/v1/health/scheduler` for monitoring
  - Active/paused/in-flight job counts
  - Aggregated metrics and performance data
  - Integration with ops monitoring systems
- **AgentPin JWT Field**: Cryptographic identity verification on CronJobDefinition
  - ES256 (ECDSA P-256) signature verification
  - Domain-anchored agent identity
  - `require_agent_pin` policy enforcement
  - Prevents unauthorized agent execution

#### 🔒 Security Enhancements
- **New SecurityEventType Variants**:
  - `CronJobDeadLettered`: Job moved to dead-letter queue after max retries
  - `AgentPinVerificationFailed`: AgentPin JWT validation failure
- **Policy Enforcement**: Enhanced security checks before scheduled execution
  - Time window restrictions
  - Capability requirements
  - Human approval workflows
  - AgentPin cryptographic verification

#### 📋 Documentation
- **Comprehensive Scheduling Guide**: [`docs/scheduling.md`](docs/scheduling.md)
  - Complete architecture overview
  - DSL syntax reference (cron and at/one-shot)
  - CLI command reference
  - Heartbeat pattern guide
  - Session isolation strategies
  - Delivery routing configuration
  - Policy enforcement examples
  - Production hardening best practices
  - HTTP API endpoint reference
  - SDK examples (JS + Python)
  - Configuration reference

### Improved

#### Reliability & Stability
- **Graceful Shutdown**: Enhanced in-flight job tracking during scheduler shutdown
- **Error Recovery**: Better retry logic with exponential backoff
- **State Management**: More robust job state transitions with ACID guarantees
- **Audit Trail**: Complete lifecycle tracking for all scheduled jobs

#### Performance
- **Optimized Tick Loop**: Reduced scheduler overhead with efficient job selection
- **Concurrent Execution**: Improved throughput with configurable global concurrency
- **Resource Management**: Better CPU and memory utilization tracking

### Fixed
- **Scheduler Stability**: Resolved edge cases in job state management
- **Heartbeat Memory Leaks**: Fixed unbounded context growth in long-running agents
- **Concurrency Deadlocks**: Eliminated potential deadlocks under high load
- **Metric Collection**: Fixed race conditions in metrics aggregation

### Breaking Changes
- **CronJobDefinition Schema**: Added new fields (`max_concurrent`, `agent_pin_jwt`)
  - Migration: Existing jobs work without changes (optional fields default to safe values)
- **HeartbeatContextMode**: New enum for session isolation control
  - Migration: Defaults to `EphemeralWithSummary` (previous behavior)

### Migration from v0.9.0
No breaking API changes. All v0.9.0 scheduled jobs continue to work.

Optional enhancements:
1. Add `max_concurrent` limits to high-frequency jobs
2. Enable `max_jitter_seconds` to spread job starts
3. Configure `agent_pin_jwt` for identity verification
4. Set `default_max_retries` to enable dead-letter queue

## [0.9.0] - 2026-01-15

### Added

#### 🚀 Delivery Routing & Policy Enforcement
- **DeliveryRouter Trait**: Pluggable output routing system
  - [`crates/runtime/src/scheduler/delivery.rs`](crates/runtime/src/scheduler/delivery.rs): Core delivery abstractions
  - DefaultDeliveryRouter implementation with multiple channels
- **Delivery Channels**: Six built-in output destinations
  - **Webhook**: HTTP POST with configurable headers and authentication
  - **Slack**: Slack webhook and API integration
  - **Email**: SMTP email delivery with templates
  - **Custom**: User-defined delivery handlers
  - **Stdout**: Console output for development
  - **LogFile**: Job-specific log file persistence
- **PolicyGate**: Schedule policy enforcement before execution
  - [`crates/runtime/src/scheduler/policy.rs`](crates/runtime/src/scheduler/policy.rs): Policy evaluation engine
  - Integration with RealPolicyParser (replacing stub in repl-core)
  - Support for time windows, capabilities, approvals, and AgentPin requirements
- **Real Policy Parser**: Production-grade policy evaluation
  - Replaced stub implementation with full policy DSL support
  - Condition evaluation with complex boolean logic
  - Integration with security audit trail

#### 🌐 HTTP API Schedule Endpoints
- **Complete Schedule Management API**: 10 RESTful endpoints with OpenAPI annotations
  - `POST /api/v1/schedule`: Create new scheduled job
  - `GET /api/v1/schedule`: List all jobs (filterable by status, agent ID)
  - `GET /api/v1/schedule/{job_id}`: Get job details
  - `PUT /api/v1/schedule/{job_id}`: Update job configuration
  - `DELETE /api/v1/schedule/{job_id}`: Delete job
  - `POST /api/v1/schedule/{job_id}/pause`: Pause job
  - `POST /api/v1/schedule/{job_id}/resume`: Resume paused job
  - `POST /api/v1/schedule/{job_id}/run`: Trigger immediate execution
  - `GET /api/v1/schedule/{job_id}/history`: Get run history
  - `GET /api/v1/schedule/{job_id}/next_run`: Get next scheduled run time
- **OpenAPI Integration**: Full Swagger/OpenAPI 3.0 documentation
  - Interactive API explorer with Swagger UI
  - Request/response schema definitions
  - Authentication examples

#### 📦 SDK Integration
- **JavaScript SDK ScheduleClient**: Complete TypeScript SDK for schedule management
  - [`symbiont-sdk-js/src/schedule.ts`](../symbiont-sdk-js/src/schedule.ts): Schedule client implementation
  - Full CRUD operations for jobs
  - Run history and status queries
  - Webhook and Slack delivery configuration
- **Python SDK ScheduleClient**: Full Python SDK with async support
  - [`symbiont-sdk-python/src/symbiont/schedule.py`](../symbiont-sdk-python/src/symbiont/schedule.py): Schedule client implementation
  - Type hints and dataclass models
  - Idiomatic Python API design

### Improved

#### Developer Experience
- **SDK Examples**: Comprehensive examples in both JavaScript and Python
  - Job creation and lifecycle management
  - Delivery routing configuration
  - Policy enforcement patterns
- **API Documentation**: Enhanced endpoint documentation with usage examples
- **Error Handling**: Better error messages for delivery failures and policy violations

#### Operational Excellence
- **Delivery Retry Logic**: Configurable retry with exponential backoff
- **Webhook Timeout**: Configurable timeout for webhook delivery
- **Channel Fallback**: Graceful degradation when delivery channels fail

### Fixed
- **Policy Parser Integration**: Fixed integration issues between scheduler and policy engine
- **Delivery Error Handling**: Improved error propagation for failed deliveries
- **SDK Type Safety**: Enhanced type definitions in both JS and Python SDKs

## [0.8.0] - 2025-12-10

### Added

#### 💓 Heartbeat Pattern & DSL
- **Heartbeat Agent Pattern**: Continuous monitoring with assessment-action-sleep cycles
  - [`crates/runtime/src/scheduler/heartbeat.rs`](crates/runtime/src/scheduler/heartbeat.rs): Heartbeat execution engine
  - HeartbeatConfig for iteration limits and context management
  - HeartbeatContextMode enum for session isolation strategies
  - HeartbeatAssessment tracking for agent decisions
- **DSL Grammar**: Schedule definition blocks in Symbiont DSL
  - [`crates/dsl/src/grammar/schedule.pest`](crates/dsl/src/grammar/schedule.pest): Pest grammar for schedule blocks
  - Cron expression syntax with validation
  - At/one-shot timestamp syntax (ISO 8601)
  - Nested policy and heartbeat configuration blocks
- **DSL Schedule Extraction**: Parse and validate schedule definitions from DSL files
  - [`crates/dsl/src/schedule.rs`](crates/dsl/src/schedule.rs): Schedule AST and validation
  - Integration with existing DSL parser infrastructure
  - Semantic validation (cron syntax, timestamp format, policy rules)

#### ⌨️ CLI Subcommands
- **`symbi cron` Command Group**: Complete CLI for schedule management
  - [`src/commands/cron/mod.rs`](src/commands/cron/mod.rs): Command router and shared utilities
  - **`symbi cron list`**: List jobs with filtering (status, agent ID)
  - **`symbi cron add`**: Create job from DSL file or JSON
  - **`symbi cron remove`**: Delete job by ID or name
  - **`symbi cron pause`**: Pause job scheduling
  - **`symbi cron resume`**: Resume paused job
  - **`symbi cron status`**: Job details with next run time
  - **`symbi cron run`**: Trigger immediate execution
  - **`symbi cron history`**: View run history with filtering
- **Interactive CLI**: Rich terminal output with colors and formatting
  - Table views for job lists and history
  - Human-readable timestamps and durations
  - JSON output mode for scripting

### Improved

#### DSL Integration
- **Unified Configuration**: Schedule definitions colocated with agent definitions
- **Validation**: Comprehensive validation at parse time vs runtime
- **Error Messages**: Clear error reporting for invalid schedules

#### Developer Experience
- **CLI Discoverability**: Intuitive command structure with helpful error messages
- **Documentation**: Inline help for all CLI commands
- **Testing**: Integration tests for CLI workflows

### Fixed
- **DSL Parser**: Fixed parsing of nested schedule blocks
- **Cron Validation**: Improved cron expression validation with better error messages
- **CLI Error Handling**: Better error propagation from runtime to CLI

## [0.7.0] - 2025-11-20

### Added

#### ⏰ Cron Foundation
- **CronScheduler**: Background tick loop for scheduled execution
  - [`crates/runtime/src/scheduler/cron.rs`](crates/runtime/src/scheduler/cron.rs): Core scheduler implementation
  - 1-second tick interval with job selection by next run time
  - Concurrent execution with configurable limits
  - Graceful shutdown with in-flight job tracking
- **SQLite Persistent Job Store**: Durable job storage with ACID guarantees
  - [`crates/runtime/src/scheduler/store.rs`](crates/runtime/src/scheduler/store.rs): SqliteJobStore implementation
  - Transaction support for atomic state updates
  - Query capabilities (filter by status, agent ID, name)
  - Job run history with audit trail
- **CronJobDefinition**: Complete job lifecycle management
  - Cron expression parsing and validation
  - Job states: Active, Paused, Completed, Failed
  - One-shot job support with `at` timestamp field
  - Delivery configuration (channels, webhooks, Slack, email)
- **CronScheduled ExecutionMode**: New variant in AgentExecutionMode enum
  - Integration with existing scheduler infrastructure
  - Session management for scheduled agents
  - Context lifecycle hooks for pre/post execution
- **One-Shot Job Support**: Jobs that run once at a specific time
  - ISO 8601 timestamp parsing
  - Automatic job completion after successful execution
  - Failure handling with retry logic
- **Audit-Aware Run Records**: JobRunRecord with security event integration
  - Execution metadata (start time, duration, status)
  - Output capture and storage
  - Error message tracking
  - Integration with SecurityEventType for audit trail

#### 📊 Monitoring & Observability
- **Job Status Tracking**: Real-time job state monitoring
  - Next run time calculation
  - Last run status and duration
  - Failure count and retry tracking
- **Run History**: Persistent execution history per job
  - Queryable by status, time range
  - Success/failure statistics
  - Performance metrics (execution time)

### Improved

#### Scheduler Architecture
- **Separation of Concerns**: Clean separation between scheduler, store, and execution engine
- **Testability**: Mockable components for unit testing
- **Configuration**: Flexible CronSchedulerConfig for operational tuning

#### Runtime Integration
- **AgentContext Integration**: Seamless integration with existing context management
- **Policy Enforcement**: Placeholder for policy gates (implemented in v0.9.0)
- **Delivery Routing**: Framework for output delivery (implemented in v0.9.0)

### Fixed
- **Cron Expression Parsing**: Robust parsing with validation
- **Timezone Handling**: UTC-based scheduling with clear timezone semantics
- **Concurrency Safety**: Thread-safe job state management

### Dependencies
- **Added**: `cron` crate for expression parsing and scheduling
- **Added**: `rusqlite` for persistent job storage

## [0.6.1] - 2025-11-16

### Fixed
- **Compilation Issues**: Resolved crates.io publishing compilation errors
  - Fixed SecureMessage API usage with correct field names and types
  - Added missing SystemTime import for timestamp handling
  - Fixed ModelLogger API compatibility
  - Added missing dependencies (tokio, serde) to REPL crates
  - Fixed HttpInputConfig struct with required fields
  - Resolved match arm type compatibility issues in JSON-RPC server

### Dependencies
- **Version Specifications**: Added proper version specifications to all workspace dependencies for crates.io publishing

## [0.6.0] - 2025-11-15

### Added

#### 🧠 Complete REPL System (New)
- **Interactive Development Environment**: Full REPL (Read-Eval-Print Loop) system for Symbiont DSL
  - [`crates/repl-core`](crates/repl-core): Core REPL engine with DSL evaluation, session management, and policy enforcement
  - [`crates/repl-cli`](crates/repl-cli): Interactive CLI interface and JSON-RPC server for programmatic access
  - [`crates/repl-proto`](crates/repl-proto): JSON-RPC protocol definitions for client-server communication
  - [`crates/repl-lsp`](crates/repl-lsp): Language Server Protocol implementation for IDE integration
- **Agent Lifecycle Management**: Create, start, stop, pause, resume, and destroy agents through REPL
- **Real-time Monitoring**: Execution monitoring with statistics, traces, and performance metrics
- **Session Management**: Snapshot and restore REPL sessions with persistent state
- **Policy Integration**: Built-in policy checking and capability gating for security

#### 🏢 Enterprise Features (New)
- **Suspended Agent Tracking**: Enterprise scheduler with advanced agent state management
  - [`enterprise/src/scheduler.rs`](enterprise/src/scheduler.rs): Enhanced scheduler with suspension tracking
  - Configurable suspension criteria and automatic resume capabilities
  - Integration with base runtime scheduler maintaining full compatibility
- **Retention Policy Scheduler**: Automated data lifecycle management
  - [`enterprise/docs/RETENTION_POLICY_SCHEDULER.md`](enterprise/docs/RETENTION_POLICY_SCHEDULER.md): Comprehensive retention policy system
  - Automatic cleanup of expired context items and memories
  - Configurable retention policies with compliance support
  - Background task execution with monitoring and metrics

#### 🛡️ AI-Driven Tool Review System (New)
- **Automated Security Analysis**: Complete workflow for MCP tool review and signing
  - [`enterprise/src/tool_review/`](enterprise/src/tool_review/): Tool review orchestrator and components
  - AI-powered security analysis with RAG (Retrieval-Augmented Generation)
  - Human oversight integration with streamlined review interface
  - Digital signing and verification of approved tools
- **Security Assessment**: Risk-based analysis with configurable severity levels
  - Vulnerability detection and impact assessment
  - Automated recommendations with confidence scoring
  - Audit trail and compliance reporting

#### ☁️ E2B Sandbox Integration (New)
- **Cloud Sandbox Support**: E2B.dev integration for secure code execution
  - [`crates/runtime/src/sandbox/e2b.rs`](crates/runtime/src/sandbox/e2b.rs): E2B sandbox implementation
  - Multi-tier sandbox architecture (Docker, gVisor, Firecracker, E2B)
  - Automatic tier selection based on risk assessment
  - Remote execution capabilities with enhanced isolation

#### 📊 Enhanced Scheduler Features
- **Real Task Execution**: Production-grade task processing capabilities
  - Process spawning with secure execution environments
  - Resource monitoring (CPU, memory) with 5-second intervals
  - Health checks and automatic failure detection
  - Support for ephemeral, persistent, scheduled, and event-driven execution modes
- **Graceful Shutdown**: Enhanced termination handling
  - 30-second graceful termination period with force termination fallback
  - Resource cleanup and metrics persistence
  - Queue cleanup and state synchronization

#### 📋 Documentation & Architecture
- **Data Directory Design**: Comprehensive directory structure specification
  - [`data_directory_structure_design.md`](data_directory_structure_design.md): Enhanced data persistence architecture
  - Unified management of agent contexts, logs, prompts, and vector database storage
  - Migration utilities and backward compatibility support
- **Tool Review Documentation**: Complete workflow documentation
  - [`docs/tool_review_workflow.md`](docs/tool_review_workflow.md): AI-driven tool review process
  - Security analysis procedures and human oversight protocols
- **REPL Guide**: Comprehensive user and developer documentation
  - [`docs/repl-guide.md`](docs/repl-guide.md): Complete REPL usage guide
  - Interactive examples and integration patterns

#### 🔧 Release Management
- **Version Bump**: Updated to 0.6.0 across all workspace crates
- **Documentation Updates**: Updated version references in documentation and examples

### Improved

#### Developer Experience
- **Unified Workspace**: Enhanced project organization with REPL crates
  - Consistent versioning across all workspace members
  - Improved dependency management between crates
- **IDE Integration**: Language Server Protocol support for enhanced development
  - Syntax highlighting and completion for Symbiont DSL
  - Real-time error checking and validation
  - Integrated debugging capabilities

#### Enterprise Scheduler
- **Advanced State Management**: Enhanced agent lifecycle tracking
  - Suspension and resume capabilities with configurable criteria
  - Resource optimization during agent suspension periods
  - Seamless integration with existing scheduler infrastructure
- **Compliance & Monitoring**: Enterprise-grade operational capabilities
  - Comprehensive audit trails and compliance reporting
  - Advanced metrics collection and performance monitoring
  - Retention policy enforcement with automated cleanup

#### Security & Compliance
- **Enhanced Tool Security**: AI-driven security analysis and verification
  - Automated vulnerability detection with high confidence scoring
  - Human-in-the-loop verification for critical security decisions
  - Digital signing and integrity verification for tool distribution
- **Multi-tier Sandboxing**: Advanced isolation capabilities
  - Automatic risk assessment and tier selection
  - Enhanced security boundaries with cloud sandbox options
  - Improved resource management and monitoring

### Fixed
- **Scheduler Integration**: Resolved enterprise scheduler compatibility issues
- **REPL Session Management**: Fixed session persistence and restoration
- **Tool Review Workflow**: Enhanced error handling and timeout management
- **E2B Integration**: Improved authentication and endpoint configuration
- **Version References**: Updated all version references from 0.5.0 to 0.6.0 in documentation

### Breaking Changes
- **Workspace Structure**: New REPL crates require updated import statements
- **Enterprise Scheduler**: Enhanced scheduler interface with additional methods
- **Sandbox Architecture**: Updated sandbox tier enumeration with E2B support

### Dependencies
- **Added**: REPL system dependencies for interactive development
- **Updated**: Enterprise features with enhanced scheduling capabilities
- **Enhanced**: Tool review system with AI-powered analysis

### Performance Improvements
- **REPL Performance**: Optimized DSL evaluation and session management
- **Scheduler Throughput**: Enhanced task processing with real execution support
- **Tool Review Efficiency**: Streamlined security analysis workflow

## [0.5.0] - 2025-10-14

### Added

#### 🛠️ Enhanced CLI Experience
- **System Health Diagnostics**: New `symbi doctor` command for comprehensive system health checks
  - [`src/commands/doctor.rs`](src/commands/doctor.rs): Validates system dependencies, configuration, and runtime environment
  - Checks for required tools, permissions, and connectivity
  - Provides actionable recommendations for fixing issues
- **Log Management**: New `symbi logs` command for viewing and filtering application logs
  - [`src/commands/logs.rs`](src/commands/logs.rs): Real-time log streaming and filtering
  - Support for log levels, time ranges, and pattern matching
  - Integration with system logging infrastructure
- **Project Scaffolding**: New `symbi new` command for creating new agent projects
  - [`src/commands/new.rs`](src/commands/new.rs): Interactive project creation with templates
  - Pre-configured project structure with best practices
  - Multiple project templates (basic, advanced, custom)
  - Automatic dependency setup and configuration
- **Status Monitoring**: New `symbi status` command for real-time system status
  - [`src/commands/status.rs`](src/commands/status.rs): Display running agents, resource usage, and system health
  - Quick overview of active components and their states
- **Quick Start**: New `symbi up` command for rapid environment initialization
  - [`src/commands/up.rs`](src/commands/up.rs): One-command setup for development and production
  - Automatic dependency installation and service startup
  - Health checks and validation after startup

#### 📦 Installation & Distribution
- **Automated Installation Script**: New [`scripts/install.sh`](scripts/install.sh) for easy setup
  - Cross-platform installation support (Linux, macOS)
  - Automatic dependency detection and installation
  - Version management and upgrade capabilities
  - Configurable installation paths and options

#### 📋 Documentation
- **Version 1.0 Planning Documents**: Comprehensive planning for next major release
  - [`docs/v1-plan.md`](docs/v1-plan.md): Detailed roadmap and feature planning
  - [`docs/v1-plan-original.md`](docs/v1-plan-original.md): Original design documents and architecture decisions

### Improved

#### User Experience
- **CLI Interface**: Enhanced command-line interface with improved help text and error messages
  - Better command organization and discoverability
  - Consistent command structure across all operations
  - Improved error messages with actionable guidance
- **README Documentation**: Streamlined and updated README files across all languages
  - Simplified getting started guide
  - Clearer feature descriptions and use cases
  - Updated installation instructions
  - Better examples and quick start guides

#### Developer Experience
- **Project Structure**: Enhanced organization for better maintainability
  - Clearer separation of concerns in command modules
  - Improved code organization in [`src/commands/mod.rs`](src/commands/mod.rs:5)
- **Main CLI Entry Point**: Updated [`src/main.rs`](src/main.rs) with new command routing
  - Better command registration and handling
  - Enhanced error handling and logging
  - Improved startup performance

### Fixed
- **CLI Command Registration**: Properly integrated new commands into main CLI interface
- **Error Handling**: Improved error messages and recovery in CLI commands
- **Documentation Links**: Fixed broken references in README files across all language versions

### Performance Improvements
- **Startup Time**: Optimized CLI initialization and command loading
- **Log Processing**: Enhanced log streaming performance for real-time monitoring
- **Status Checks**: Faster system status queries and health checks

## [0.4.0] - 2025-08-28

### Added

#### 🧠 SLM-First Architecture (New)
- **Policy-Driven Routing Engine**: Intelligent routing between Small Language Models (SLMs) and Large Language Models (LLMs)
  - [`crates/runtime/src/routing/engine.rs`](crates/runtime/src/routing/engine.rs): Core routing engine with SLM-first preference and LLM fallback
  - [`crates/runtime/src/routing/policy.rs`](crates/runtime/src/routing/policy.rs): Configurable policy evaluation with rule-based decision logic
  - [`crates/runtime/src/routing/config.rs`](crates/runtime/src/routing/config.rs): Comprehensive routing configuration management
  - [`crates/runtime/src/routing/decision.rs`](crates/runtime/src/routing/decision.rs): Route decision types and execution paths
- **Task Classification System**: Automatic categorization of requests for optimal model selection
  - Task-aware routing with capability matching
  - Pattern recognition and keyword analysis for task classification
- **Confidence-Based Quality Control**: Adaptive learning system for model performance tracking
  - [`crates/runtime/src/routing/confidence.rs`](crates/runtime/src/routing/confidence.rs): Confidence monitoring and threshold management
  - Real-time quality assessment with configurable confidence thresholds
  - Automatic fallback on low-confidence responses

#### ⚡ Performance & Reliability
- **Thread-Safe Operations**: Full async/await support with proper concurrency handling
- **Error Recovery**: Graceful fallback mechanisms with exponential backoff retry logic
- **Runtime Configuration**: Dynamic policy updates and threshold adjustments without restart
- **Comprehensive Logging**: Detailed audit trail of routing decisions and performance metrics

### Improved

#### Routing & Model Management
- **Model Catalog Integration**: Deep integration with existing model catalog for SLM selection
- **Resource Management**: Intelligent resource allocation and constraint handling
- **Load Balancing**: Multiple strategies for distributing requests across available models
- **Scheduler Integration**: Seamless integration with the existing agent scheduler

#### Developer Experience
- **Comprehensive Testing**: Complete test coverage for all routing components with mock implementations
- **Documentation**: Extensive design documents and implementation guides
  - [`docs/slm_config_design.md`](docs/slm_config_design.md): SLM configuration architecture
  - [`docs/router_design.md`](docs/router_design.md): Router design and implementation guide
  - [`docs/unit_testing_guide.md`](docs/unit_testing_guide.md): Testing methodology and coverage
- **Configuration Validation**: Enhanced validation of routing policies and model configurations

### Fixed
- **Module Exports**: Fixed routing module structure in [`crates/runtime/src/routing/mod.rs`](crates/runtime/src/routing/mod.rs:5)
  - Added missing `pub mod config;` and `pub mod policy;` declarations
  - Added corresponding `pub use` statements for proper re-exports
- **Task Type Updates**: Replaced deprecated `TaskType::TextGeneration` with `TaskType::CodeGeneration`
  - Updated routing engine references throughout codebase
  - Fixed task type usage in test modules and policy evaluation
- **Import Resolution**: Resolved compilation errors in routing components
  - Updated ModelLogger constructor calls to match current API
  - Fixed import paths in test modules for proper dependency resolution
- **Code Quality**: Applied clippy suggestions and resolved all warnings
  - Improved code patterns and removed unused imports
  - Enhanced error handling and async operation safety

### Performance Improvements
- **Routing Throughput**: Optimized routing decision performance with efficient policy evaluation
- **Memory Efficiency**: Reduced memory overhead in confidence monitoring and statistics tracking
- **Async Operations**: Enhanced async runtime efficiency for concurrent request handling
- **Configuration Loading**: Optimized configuration parsing and validation performance

### Breaking Changes
- **Routing API**: New routing engine interface with SLM-first architecture
- **Task Classification**: Updated task type enumeration with `CodeGeneration` replacing `TextGeneration`
- **Configuration Schema**: Enhanced routing configuration structure with policy-driven settings

## [0.3.1] - 2025-08-10

### Added

#### 🔒 Security Enhancements
- **Centralized Configuration Management**: New [`config.rs`](crates/runtime/src/config.rs) module for secure configuration handling
  - Environment variable abstraction layer with validation
  - Multiple secret key providers (environment, file, external services)
  - Centralized configuration access patterns
- **Enhanced CI/CD Security**: Automated security scanning in GitHub Actions
  - Daily cargo audit vulnerability scanning
  - Clippy security lints integration
  - Secret leak detection in build pipeline

#### 📋 API Documentation
- **SwaggerUI Integration**: Interactive API documentation for HTTP endpoints
  - Auto-generated OpenAPI specifications
  - Interactive API testing interface
  - Complete endpoint documentation with examples

### Security Fixes

#### 🛡️ Critical Vulnerability Resolutions
- **RUSTSEC-2022-0093**: Fixed ed25519-dalek Double Public Key Signing Oracle Attack
  - Updated from v1.0.1 → v2.2.0
- **RUSTSEC-2024-0344**: Resolved curve25519-dalek timing variability vulnerability
  - Updated from v3.2.0 → v4.1.3 (transitive dependency)
- **RUSTSEC-2025-0009**: Fixed ring AES panic vulnerability
  - Updated from v0.16 → v0.17.12
- **Timing Attack Prevention**: Implemented constant-time token comparison
  - Replaced vulnerable string comparison in authentication middleware
  - Added `subtle` crate for constant-time operations
  - Enhanced authentication logging and error handling

### Improved

#### Configuration Management
- **Environment Variable Security**: Eliminated direct `env::var` usage throughout codebase
- **Secret Handling**: Secure configuration management with validation
- **Error Handling**: Enhanced configuration error reporting and validation

#### Authentication & Security
- **Middleware Security**: Updated authentication middleware to use configuration management
- **Request Logging**: Enhanced security logging for authentication failures
- **Token Validation**: Improved bearer token validation with timing attack prevention

### Dependencies

#### Security Updates
- **Updated**: `ed25519-dalek` from v1.0.1 to v2.2.0 (critical security fix)
- **Updated**: `reqwest` from v0.11 to v0.12 (security and performance)
- **Updated**: `ring` from v0.16 to v0.17.12 (AES panic fix)
- **Added**: `subtle` v2.5 for constant-time cryptographic operations

#### Documentation & Tooling
- **Added**: `utoipa` and `utoipa-swagger-ui` for API documentation generation
- **Enhanced**: CI/CD security workflow with automated vulnerability scanning

### Verification
- ✅ **cargo audit**: All critical vulnerabilities resolved
- ✅ **cargo clippy**: No security or performance warnings
- ✅ **Timing attack tests**: Constant-time comparison verified
- ✅ **Configuration migration**: Seamless upgrade path from v0.3.0

## [0.3.0] - 2025-08-09

### Added

#### 🚀 HTTP API Server (New)
- **Complete API Server**: Full-featured HTTP server implementation using Axum framework
  - RESTful endpoints for agent management, execution, and monitoring
  - Authentication middleware with bearer token and JWT support
  - CORS support and comprehensive security headers
  - Request tracing and structured logging
  - Graceful shutdown with active request completion
- **Agent Management API**: Create, update, delete, and monitor agents via HTTP
  - Agent status tracking with real-time metrics
  - Agent execution history and performance data
  - Agent configuration updates without restart
- **System Monitoring**: Health checks, metrics collection, and system status endpoints
  - Real-time system resource utilization
  - Agent scheduler statistics and performance metrics
  - Comprehensive health check with component status

#### 🧠 Advanced Context & Knowledge Management (New)
- **Hierarchical Memory System**: Multi-layered memory architecture for agents
  - **Working Memory**: Variables, active goals, attention focus for immediate processing
  - **Short-term Memory**: Recent experiences and temporary information
  - **Long-term Memory**: Persistent knowledge and learned experiences
  - **Episodic Memory**: Structured experience episodes with events and outcomes
  - **Semantic Memory**: Concept relationships and domain knowledge graphs
- **Knowledge Base Operations**: Comprehensive knowledge management capabilities
  - **Facts**: Subject-predicate-object knowledge with confidence scoring
  - **Procedures**: Step-by-step procedural knowledge with error handling
  - **Patterns**: Learned behavioral patterns with occurrence tracking
  - **Knowledge Sharing**: Inter-agent knowledge sharing with trust scoring
- **Context Persistence**: File-based and configurable storage backend
  - Automatic context archiving and retention policies
  - Compression and encryption support for sensitive data
  - Migration utilities for legacy storage formats
- **Vector Database Integration**: Semantic search and similarity matching
  - Qdrant integration for high-performance vector operations
  - Embedding generation and storage for context items
  - Batch operations for efficient data processing
- **Context Examples**: Comprehensive [`context_example.rs`](crates/runtime/examples/context_example.rs) demonstration

#### ⚡ Production-Grade Agent Scheduler (New)
- **Priority-Based Scheduling**: Multi-level priority queue with resource-aware scheduling
  - Configurable priority levels and scheduling algorithms
  - Resource requirements tracking and allocation
  - Load balancing with multiple strategies (round-robin, resource-based)
- **Task Management**: Complete lifecycle management for agent tasks
  - Task health monitoring and failure detection
  - Automatic retry logic with exponential backoff
  - Timeout handling and graceful termination
- **System Monitoring**: Real-time scheduler metrics and health monitoring
  - Agent performance tracking (CPU, memory, execution time)
  - System capacity monitoring and utilization alerts
  - Comprehensive scheduler statistics and dashboards
- **Graceful Shutdown**: Production-ready shutdown with active task completion
  - Resource cleanup and allocation tracking
  - Metrics persistence and system state preservation
  - Configurable shutdown timeouts and force termination

#### 📊 Enhanced Documentation & Examples
- **Production Examples**: Real-world usage patterns and best practices
  - RAG engine integration with [`rag_example.rs`](crates/runtime/examples/rag_example.rs)
  - Context persistence and management workflows
  - Agent lifecycle and resource management
- **API Reference**: Complete HTTP API documentation with examples
  - OpenAPI-compatible endpoint specifications
  - Authentication and authorization guides
  - Integration examples for common use cases

### Improved

#### Runtime Stability & Performance
- **Memory Management**: Optimized memory usage with configurable limits
- **Error Handling**: Enhanced error propagation and recovery mechanisms
- **Async Performance**: Improved async runtime efficiency and task scheduling
- **Resource Utilization**: Better CPU and memory resource management

#### Configuration & Deployment
- **Feature Flags**: Granular feature control for different deployment scenarios
  - `http-api`: HTTP server and API endpoints
  - `http-input`: Webhook input processing
  - `vector-db`: Vector database integration
  - `embedding-models`: Local embedding model support
- **Directory Structure**: Standardized data directory layout
  - Separate directories for state, logs, prompts, and vector data
  - Automatic directory creation and permission management
  - Legacy migration utilities for existing deployments

#### Developer Experience
- **Examples**: Comprehensive example implementations for all major features
- **Testing**: Enhanced test coverage with integration tests
- **Logging**: Structured logging with configurable verbosity levels
- **Debugging**: Improved debugging capabilities with detailed metrics

### Fixed
- **Scheduler Deadlocks**: Resolved potential deadlock conditions in agent scheduling
- **Memory Leaks**: Fixed memory leaks in context management and vector operations
- **Graceful Shutdown**: Improved shutdown reliability under high load
- **Configuration Validation**: Enhanced validation of configuration parameters
- **Error Recovery**: Better error recovery in network and storage operations

### Dependencies
- **Added**: Axum 0.7 for HTTP server implementation
- **Added**: Tower and Tower-HTTP for middleware and CORS support
- **Added**: Governor for rate limiting capabilities
- **Added**: Qdrant-client 1.14.0 for vector database operations
- **Updated**: Tokio async runtime optimizations
- **Updated**: Enhanced serialization with serde improvements

### Breaking Changes
- **Context API**: Updated context management API with hierarchical memory model
- **Scheduler Interface**: New scheduler trait with enhanced lifecycle management
- **Configuration Format**: Updated configuration structure for directory management

### Performance Improvements
- **Scheduler Throughput**: Up to 10x improvement in agent scheduling performance
- **Memory Efficiency**: 40% reduction in memory usage for large context operations
- **Vector Search**: Optimized vector database operations with batch processing
- **HTTP Response Time**: Sub-100ms response times for standard API operations

### Security Enhancements
- **Authentication**: Multi-factor authentication support for HTTP API
- **Encryption**: Enhanced encryption for data at rest and in transit
- **Access Control**: Improved permission management for context operations
- **Data Protection**: Secure handling of sensitive agent data and configurations

## Installation

### Docker
```bash
docker pull ghcr.io/thirdkeyai/symbi:v0.3.0
```

### Cargo (with all features)
```bash
cargo install symbi-runtime --features full
```

### Cargo (minimal installation)
```bash
cargo install symbi-runtime --features minimal
```

### From Source
```bash
git clone https://github.com/thirdkeyai/symbiont.git
cd symbiont
git checkout v0.3.0
cargo build --release --features full
```

## Quick Start - HTTP API

```rust
use symbi_runtime::api::{HttpApiServer, HttpApiConfig};

let config = HttpApiConfig {
    bind_address: "0.0.0.0".to_string(),
    port: 8080,
    enable_cors: true,
    enable_tracing: true,
};

let server = HttpApiServer::new(config);
server.start().await?;
```

## Quick Start - Context Management

```rust
use symbi_runtime::context::{StandardContextManager, ContextManagerConfig};

let config = ContextManagerConfig {
    max_contexts_in_memory: 1000,
    enable_auto_archiving: true,
    enable_vector_db: true,
    ..Default::default()
};

let context_manager = StandardContextManager::new(config, "system").await?;
let session_id = context_manager.create_session(agent_id).await?;
```

---

**Full Changes**: [v0.1.2...v0.3.0](https://github.com/thirdkeyai/symbiont/compare/v0.1.2...v0.3.0)

## [0.1.1] - 2025-07-26

### Added

#### Secrets Management System
- HashiCorp Vault backend with multiple authentication methods:
  - Token-based authentication
  - Kubernetes service account authentication
  - AWS IAM role authentication (framework ready)
  - AppRole authentication
- Encrypted file backend with AES-256-GCM encryption
- OS keychain integration for master key storage
- Audit trail for all secrets operations
- Agent-scoped secret namespaces
- CLI subcommands for encrypt/decrypt/edit operations

#### Security & Compliance
- Code of Conduct and Security Policy documentation
- Cosign container image signing
- Container security scanning with Trivy

#### Infrastructure
- Tag-based Docker builds with semantic versioning
- Multi-architecture container support (linux/amd64, linux/arm64)
- GitHub Container Registry integration

### Improved

#### Runtime Components
- MCP client error handling and stability
- RAG engine async context manager API
- HTTP API reliability (optional feature)
- Tool execution and sandboxing integration
- Vector database integration with Qdrant

#### Documentation
- Security model documentation
- API reference with examples
- Clear OSS vs Enterprise feature distinction
- Development and contribution guidelines

#### Development Experience
- Environment configuration with `.env` support
- Test coverage (17/17 secrets management tests passing)
- Error messages and debugging capabilities

### Fixed
- Import naming conflicts in test modules
- RAG engine async context manager issues
- Docker registry naming for lowercase compliance
- Documentation link references
- Cargo clippy warnings and compilation errors

### Dependencies
- Added vaultrs for Vault integration
- Updated tokio for async runtime
- Added serde for configuration serialization
- Added thiserror for error handling

### Known Issues
- Windows keychain integration pending

## Installation

### Docker
```bash
docker pull ghcr.io/thirdkeyai/symbi:v0.1.1
```

### From Source
```bash
git clone https://github.com/thirdkeyai/symbiont.git
cd symbiont
git checkout v0.1.1
cargo build --release
```

For the complete list of changes, see the [commit history](https://github.com/thirdkeyai/symbiont/compare/v0.1.0...v0.1.1).
