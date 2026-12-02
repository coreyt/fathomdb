---
title: MCP Server Interface (fathomdb-mcp)
date: 2026-11-29
target_release: 0.8.34
desc: Launch contract, JSON config, SC-01..SC-10 startup matrix, continuations/frozen_context, error model, and embedded Rust Adapter API for fathomdb-mcp
blast_radius: src/rust/crates/fathomdb-mcp/**; dev/design/mcp-adapter/*.md; docs/reference/mcp.md; docs/guides/mcp-server.md
status: locked
---

# MCP Server Interface (`fathomdb-mcp`)

Authoritative server/runtime contract for `fathomdb-mcp` (`0.8.34`,
[`ADR-0.8.32-mcp-read-write-and-distribution.md`](../adr/ADR-0.8.32-mcp-read-write-and-distribution.md)
and [`ADR-0.8.32-caller-scope-isolation.md`](../adr/ADR-0.8.32-caller-scope-isolation.md)).
Behavioral requirements live in [`dev/design/mcp-adapter/requirements.md`](../design/mcp-adapter/requirements.md)
(`MR-###`, `AC32-MCP-SAFETY-01`–`09`). Common tool arguments, compact text
grammar, field census, hints vocabulary, and per-tool schemas (`7` read + `2`
opt-in write tools) live in [`mcp-tools.md`](mcp-tools.md).

By default `fathomdb-mcp` runs strictly **read-only** (`allow_writes: false`),
exposing `7` read-only tools (`list_stores`, `use_store`, `orient`, `search`,
`fetch`, `expand`, `feedback`) with bounded exact frozen-evidence retrieval.
Write tools (`actuate`, `put_latest_state`) are opt-in per store, require a
non-empty writable `scope`, enforce strict-only atomic writes with idempotent
`(store, scope, operation_id)` replay and CAS `expected_write_boundary`, and
never expose recovery, erasure, migration, bulk writes, or raw SQL.

## 1. Launch

```text
fathomdb-mcp --config <path.json>
fathomdb-mcp --config <path.json> --check-config
```

- Transport is stdio only: `stdout` carries MCP JSON-RPC only; diagnostics go to
  `stderr` (`MR-002`).
- `--check-config` validates the config, prints a JSON report to `stderr`, and
  exits `0` (valid) or `2` (invalid) without opening any store.
- Exit codes: `0` normal shutdown (stdin closed, before or after `initialize`;
  unparsable lines are ignored by transport); `2` invalid config or arguments;
  `1` other startup/handshake protocol failure. Store open failures never exit
  the process (`MR-003.3`).

## 2. Configuration (JSON; `ADR-0.6.0-operator-config-json-only`)

| Key | Type | Default | Rule |
| --- | --- | --- | --- |
| `stores` | object `name -> {path, create?, eager?, allow_writes?, scope?, sync_mode?, allowed_kinds?, allowed_node_kinds?, allowed_edge_kinds?, allowed_collections?}` | `{}` | `path` absolute or relative to config file. `create` (default `false`; requires `allow_writes: true`, `SC-03`) passes `OpenOptions.create_if_missing` (`EP-07`), mapping `DatabaseNotFound` to `unavailable/missing_file`. `eager` opens at launch. `allow_writes` (default `false`) requires non-empty writable `scope` (`SC-01`, `SC-02`). `scope` is a string shorthand or `{read: [...], write?: "..."}`. `sync_mode` (`"normal"` \| `"full"`) configures `OpenOptions::with_sync_mode` on write-enabled stores (`SC-03`, `SC-05`, `SC-06`). `allowed_*` are write-only allowlists (`SC-03`). |
| `roots` | array of `{path, suffix?}` | `[]` | Existing directory; regular files directly inside ending in `suffix` (default `.sqlite`) matching store-name grammar. Non-recursive, no symlinks, strictly read-only (`SC-05`). Explicit `stores` wins over `roots`. |
| `default_store` | string \| null | `null` | Session default when `store` omitted; must be addressable (`SC-09`). |
| `allow_writes` | bool | `false` | Global write posture (`SC-05` forbids pairing with `roots`). Legacy key `"write"` rejected (`SC-04`). |
| `idle_timeout_secs` | int `>= 0` | `60` | `0` = never close (`MR-005.4`). |
| `max_open_stores` | int | `1` | Must be `1` in `0.8.34` (`MR-005.7`; multiple `eager: true` rejected by `SC-07`). |
| `admission_cap` | int `1..=7` | `4` | In-flight calls per store incl. abandoned (`MR-033.2`); FIFO wait until deadline. |
| `queue_limit` | int `>= 1` | `32` | Max waiting callers per store (`busy/admission`, `queue_full` when full). |
| `call_deadline_ms` | int `>= 100` | `10000` | Bounds wait for store open/permit (`busy/admission`, `deadline`). Does not abort started calls. |
| `run_limit_ms` | int `>= call_deadline_ms` | `max(30000, call_deadline_ms)` | Bounds started call (`SC-09` rejects `< call_deadline_ms`); returns `timeout/deadline` and tracks per-store blocking drain fence (`AC32-MCP-SAFETY-06`). Emits 1 s progress notifications when progress token is present. |
| `default_max_tokens` | int `>= 256` | `4000` | Default token budget (`MR-041.3`). |
| `snippet_bytes` | int `40..=2000` | `300` | UTF-8 byte cap for EP-17 snippets (head `min(48, snippet_bytes / 2)`). `snippet_chars` is unknown. |
| `search_mode` | `"text"` \| `"hybrid"` | `"text"` | `"hybrid"` requires `use_default_embedder: true` (`SC-09`). |
| `use_default_embedder` | bool | `false` | Passed to `OpenOptions`. |
| `telemetry_dir` | path \| null | `null` | Enables `<dir>/<store>.<pid>.<epoch>.jsonl` sink per open for `feedback`. |
| `result_format` | `"text"` \| `"structured"` | `"text"` | Case-sensitive; `"structured"` enables `structuredContent` and `outputSchema`. |
| `hints` | bool | `true` | Default for `hints` sidecar ([`mcp-tools.md`](mcp-tools.md)). |

Store names match `^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$` (not `.` or `..`). Unknown
keys fail closed.

### Startup conflict matrix (`SC-01`–`SC-10`)

Enforced identically by `--check-config`, `Config::{load,from_json_str,validate}`,
`Adapter::new`, and `Adapter::register_engine[_with_policy]`:

- **`SC-01`:** `allow_writes: true` with `scope` null, omitted, or `""`.
- **`SC-02`:** `allow_writes: true` with read-only `scope` (`write` omitted/null).
- **`SC-03`:** `allow_writes: false` with `scope.write`, `allowed_*`, `create: true`, or explicit `sync_mode`.
- **`SC-04`:** Legacy `"write"` key present.
- **`SC-05`:** `roots` paired with any write enablement (`allow_writes`, `write`, `create`, `scope`, `sync_mode`).
- **`SC-06`:** Canonical-path/symlink store aliases with incompatible settings or either enabling `allow_writes: true`.
- **`SC-07`:** Multiple `eager: true` stores when `max_open_stores == 1`.
- **`SC-08`:** Malformed/contradictory `scope` policy (empty/duplicate tokens, `"*"`, write absent from read, NUL/control bytes, bounds exceeded).
- **`SC-09`:** Non-addressable `default_store`, `search_mode: "hybrid"` without `use_default_embedder: true`, or `run_limit_ms < call_deadline_ms`.
- **`SC-10`:** Embedded `Adapter::register_engine[_with_policy]` conflicts with configured `stores[name]`, host `scope_policy`, or host `sync_mode` (`AdapterError::PolicyConflict`, engine untouched).

## 3. Continuations, response IDs & `frozen_context`

- Server-side LRU tables retain the last `256` continuations and `256` response
  IDs per store. Unknown, evicted, cross-store, or cross-epoch handles fail with
  `invalid_request/stale_handle` (remedy: "re-run the search").
- Continuation calls accept **only** `store`, `continuation`, `max_tokens`,
  `hints`, and `highlights` (anything else -> `invalid_request/bad_argument`).
- Standalone read-only continuations are exact within an epoch; embedded
  continuations are best-effort and emit `continuation_exact: false`.
- **Frozen contexts (`ADR-0.8.32 #103`):** Drift authority delegates exclusively
  to Schema 40 partitioned watermark validation (surviving idle close/reopen
  epoch bumps and unrelated additive/cross-scope writes). Partitioned drift
  fails closed with `conflict/state_drift` (remedy: re-run `search` with
  `freeze: true`).

## 4. Errors

Tool errors return MCP results with `isError: true` (structured:
`{error: {class, code, message, remedy, candidates?, detail?, busy?}}`; compact:
rendered error line). `detail` carries the SDK `ErrorKind` name; messages use
fixed templates and never quote raw SDK message text. Protocol faults and
panicking handlers return JSON-RPC errors (`MR-002.2`).

| `class` | Typical `code`s | Source |
| --- | --- | --- |
| `invalid_request` | `unknown_store`, `bad_store_name`, `unknown_argument`, `refs_not_in_response`, `bad_argument`, `unsupported_ref`, `stale_handle`, `wrong_store`, `bound_exceeded`, `writes_disabled`, `kind_not_allowed`, `forbidden_operation`, `scope_violation` | Adapter validation; SDK `InvalidArgument`, `WriteValidation`, `SchemaValidation`, `ScopeViolation`, filter errors; expansion `> 10,000` edges; read-only write refusal; `allowed_*` or operator escape hatch refusal |
| `not_found` | `not_found` | Missing record (`fetch`) or nondisclosing cross-scope reference (`AC32-MCP-SAFETY-04`) |
| `conflict` | `stale_write_boundary`, `operation_id_conflict`, `state_drift`, `lifecycle_conflict` | CAS mismatch (`observed_write_boundary`), differing `operation_id` replay, frozen drift, lifecycle conflict |
| `not_ready` | `opening`, `reopening`, `draining`, `embedder_not_ready`, `vector_disabled` | Open/drain readiness or missing/disabled vector embedder |
| `unavailable` | `open_failed`, `database_locked`, `corrupt`, `migration_refused`, `missing_file` | Store open failure (`MR-003.3`) |
| `timeout` | `deadline`, `cancelled` | Exceeded `run_limit_ms` (abandoned call retains permit until engine returns) or client cancellation |
| `busy` | `admission`, `store_switch` | Permit wait failed (`busy` carries `reason` in `{"queue_full", "deadline", "engine_overloaded"}`, `in_flight`, `queued`, `abandoned`, `stuck`; no `retry_after_ms`) or open store busy |
| `internal` | `internal`, `panic` | Unexpected internal error (never contains record content) |

## 5. Embedded Rust API (`fathomdb-mcp` library)

Public crate items (everything else is crate-private; `seams::Seams` is
`test-seams`-only):

- `Adapter::new(config: config::Config) -> Result<Adapter, AdapterError>`:
  Revalidates `config`, starts idle clock and `eager` opens inside a Tokio
  runtime (`InvalidConfig` / `NoRuntime`). `Clone` shares one registry.
- `Adapter::register_engine(&self, name, Arc<fathomdb_sdk::Engine>)` &
  `Adapter::register_engine_with_policy(&self, name, engine, HostedStorePolicy)`:
  Serves a host-owned engine (`BadStoreName`, `DuplicateStore`, `PolicyConflict`
  on `SC-10`). Adapter never opens/drains/closes hosted engines (fixed epoch 1,
  no idle timeout, excluded from `max_open_stores`, `continuation_exact: false`).
- `HostedStorePolicy`: `allow_writes`, `scope`, `sync_mode`, `allowed_kinds`,
  `allowed_node_kinds`, `allowed_edge_kinds`, `allowed_collections` (`Default` =
  read-only + `SyncMode::Normal`; builder `with_sync_mode`).
- `Adapter::connection(&self) -> edge::FathomServer`: Per-connection rmcp
  `ServerHandler` (`7` or `9` tools; `Clone` shares session).
- `Adapter::shutdown(&self)` (async): Stops admission, enforces blocking drain
  fence (`AC32-MCP-SAFETY-06`), closes adapter-opened stores (leaves hosted
  engines open).
- `AdapterError`: `InvalidConfig`, `NoRuntime`, `BadStoreName`,
  `DuplicateStore`, `PolicyConflict`.
- `config::{Config, ConfigError, StoreEntry, Root, SearchMode, Resolution, NameError}`:
  `from_json_str`, `load`, `validate`, `resolve`, `addressable_names`.
