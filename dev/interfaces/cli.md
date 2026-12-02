---
title: CLI Public Interface
date: 2026-12-01
target_release: 0.8.34
desc: Current 0.8.34 operator CLI surface (doctor, recover, migrate, export, import, exit codes, JSON wrapping)
blast_radius: src/rust/crates/fathomdb-cli/src/lib.rs; dev/design/recovery.md; dev/design/errors.md
status: locked
---

# CLI Interface

Public CLI surface for the `0.8.34` operator binary (`fathomdb`). Recovery
semantics are owned by [`recovery.md`](../design/recovery.md); shared open,
erasure, and error theory live in [`contracts/open-config.md`](contracts/open-config.md),
[`contracts/erasure-maintenance.md`](contracts/erasure-maintenance.md), and
[`contracts/errors.md`](contracts/errors.md). This file owns command roots,
concrete flags, exit-code classes, and JSON output envelopes.

## Roots & output posture

- `fathomdb recover --accept-data-loss <sub-flag>...`
- `fathomdb doctor <verb> ...`
- `fathomdb migrate --backup-dir <dir> [--allow-current] [--json] <db_path>`
- `fathomdb migrate --plan [--json] <db_path>` (`--dry-run` alias; read-only, no `--backup-dir`)
- `fathomdb migrate --restore <backup.sqlite> [--json] <db_path>` (verified rollback helper)
- `fathomdb doctor migration-history [--json] <db_path>` (read-only `_fathomdb_schema_migrations` ledger)
- `fathomdb export --out <dir_or_tar> [--include-vectors] [--include-audit] [--json] <db_path>`
- `fathomdb import --in <dir_or_tar> [--reuse-vectors] [--auto-vacuum incremental|none] [--json] <new_db_path>`

The CLI is **operator-only**: it never ships `search` / `get` / `list`
application query verbs (`ADR-0.6.0-cli-scope`). `doctor dump-mutations` is a
read-only diagnostic over `operational_mutations`, not an application query
verb. `--accept-data-loss` is declared on `recover` only (`doctor` rejects it).

- `--json` is the normative machine-readable contract on every verb, emitting
  one compact JSON object per invocation (`{ "verb": "<name>", ... }`, serde
  `snake_case` fields; non-flat reports like `IntegrityReport` nest
  `physical`/`logical`/`semantic`). `--pretty` is a human-only formatter where
  documented.
- `doctor check-integrity --full` may emit `E_CORRUPT_INTEGRITY_CHECK`; owed
  physical erasure closures emit redacted `E_ERASURE_INCOMPLETE`.

## Exit-code classes

| Code | Stable meaning | Primary owner |
| --- | --- | --- |
| `0` | successful completion with no actionable findings | this file |
| `64` | lossy `recover` action completed under `--accept-data-loss` | this file + [`recovery.md`](../design/recovery.md) |
| `65` | doctor/verification verb found actionable non-clean state | this file + [`recovery.md`](../design/recovery.md) |
| `66` | artifact export/import/materialization failure (`doctor safe-export`, `export`, `import`) | this file + [`recovery.md`](../design/recovery.md) |
| `70` | unrecoverable command, admission, or engine error | this file |
| `71` | lock-held (`DatabaseLocked`, `Closing`) or busy WAL checkpoint | this file + [`bindings.md`](../design/bindings.md) |

All runtime/open `EngineError` and `EngineOpenError` variants map to exit `70`,
except `EngineOpenError::DatabaseLocked`, `EngineError::Closing`, and
`EngineError::ErasureIncomplete` (`71`), and `doctor compact` which additionally
maps `EngineOpenError::Corruption` to `65` (and `DatabaseLocked` to `71`).
Vector open refusals emit `code: "VectorEquivalenceMismatchError"` (with
`reason`) or `code: "VectorVerificationError"` (with `probeOrdinal`,
`causeCode`, `causeMessage`, `providerKind`, `providerError`) under exit `70`
([`contracts/open-config.md`](contracts/open-config.md)).
The JSON-emitting `doctor` verbs (`compact`, `data-plane-integrity`,
`migration-history`, `verify-export`) always emit one canonical JSON object on
stdout; `--json` is accepted as an explicit compatibility flag.

## Doctor verbs (`20` subcommands)

| Verb | Synopsis | Exit class |
| --- | --- | --- |
| `check-integrity` | `fathomdb doctor check-integrity [--full] [--pretty]` | `doctor-check-*` = 0 / 65 / 70 / 71 |
| `compact` | `fathomdb doctor compact [--max-pages <n>] [--json] <db_path>` | `0 / 65 / 70 / 71` |
| `data-plane-integrity` | `fathomdb doctor data-plane-integrity [--check <kind>]... [--max-work <n>] [--max-findings <n>] [--resume <cursor>] [--unbounded] [--json] <db_path>` | `0 / 65 / 70 / 71` |
| `safe-export` | `fathomdb doctor safe-export <out> [--manifest <path>]` | `0 / 66 / 70 / 71` |
| `verify-export` | `fathomdb doctor verify-export <path> [--json]` | `0 / 65 / 70` |
| `verify-embedder` | `fathomdb doctor verify-embedder --identity <s> --dimension <n>` | `0 / 70 / 71` |
| `trace` | `fathomdb doctor trace --source-ref <id>` | `0 / 70 / 71` |
| `dump-schema` | `fathomdb doctor dump-schema` | `0 / 70 / 71` |
| `dump-row-counts` | `fathomdb doctor dump-row-counts` | `0 / 70 / 71` |
| `dump-profile` | `fathomdb doctor dump-profile` | `0 / 70 / 71` |
| `gpu`             | `fathomdb doctor gpu [--json]` | `doctor-gpu` = 0 / 65 / 70 |
| `platform` | `fathomdb doctor platform [--json]` | `0 / 70` |
| `reranker-gpu` | `fathomdb doctor reranker-gpu [--json]` | `0 / 65 / 70` |
| `cuda-allocator` | `fathomdb doctor cuda-allocator [--json]` | `0 / 70` |
| `cuda-libraries` | `fathomdb doctor cuda-libraries [--json]` | `0 / 70` |
| `recompute-mean` | `fathomdb doctor recompute-mean <db_path> [--json]` | `0 / 70 / 71` |
| `dump-mutations` | `fathomdb doctor dump-mutations <collection> [--after-id <n>] [--limit <n>] [--json] <db_path>` | `0 / 70 / 71` |
| `warm-cache` | `fathomdb doctor warm-cache ...` | `0 / 70` |
| `orphan-provenance` | `fathomdb doctor orphan-provenance [--json] <db_path>` | `doctor-check-*` = 0 / 65 / 70 / 71 |
| `migration-history` | `fathomdb doctor migration-history [--json] <db_path>` | `0 / 70` |

Completed `verify-embedder` exits `0` even on mismatch; `safe-export` exits `66`
on artifact failures and `70` (`E_CORRUPT_HEADER`) on malformed headers without
writing output; `dump-mutations` exits `0` on empty/unknown collections with
`next_after_id` exclusive paging; `orphan-provenance` exits `65` only when
`unerasable_rows > 0` (`_legacy:pre-0.8.20` is erasable via CLI recovery and is
not an issue).

### `doctor gpu` contract (Slice 70)

`doctor gpu` emits one canonical compact stdout JSON object with keys in exact
order: `schema_version` (`"fathomdb.doctor.gpu.v1"`), `policy`, `cuda_compiled`,
`status`, `effective_device`, `devices` (objects with keys `visible_ordinal`,
`uuid`, `name`, `compute_capability`), `reason`, `selected_uuid`.
`reason` and `selected_uuid` are always present and are JSON `null` when absent.
The command reads `FATHOMDB_EMBED_DEVICE` with no setter;
it does not open a database, load or download a model, write configuration, or
initialize an engine.
Explicit `cpu` returns `selected_cpu_no_cuda` before any `nvidia-smi` or CUDA
call; affirmed `arm64_sbsa` emits `cuda_incompatible` / `arm64_sbsa_unsupported`
(`auto` -> `cpu` exit `0`; forced `cuda:N` -> `null` exit `65`); Tier-2 probe
failure does not abort `doctor gpu`. `doctor gpu --help` carries the Tegra
source-build procedure verbatim without altering stdout v1 output.

Normal `Engine::open` uses `DeviceResolution`.
The CLI produces `DoctorGpuDiagnosticResult` instead; it consumes raw driver,
inventory, and allocation/provider-probe evidence and
must not serialize `DeviceResolution` as the diagnostic. Thus
`CudaProbeError::ProbeFailed` maps to `probe_failed`, not a policy-satisfied
automatic result. Closed Candle error classes: missing driver /
`CUDA_ERROR_NO_DEVICE` / `CUDA_ERROR_STUB_LIBRARY` -> `cuda_unavailable`;
driver/compat/binary/PTX/arch mismatch or compute capability below floor (`7.5`
x86_64, `8.7` Jetson) -> `cuda_incompatible`; OOM / alloc / library refusal /
unknown -> `probe_failed`.

| Requested policy / observation | CUDA activity | Status | Effective device | Devices | Selected UUID | Exit |
| --- | --- | --- | --- | --- | --- | --- |
| `cpu` (any artifact) | none | `selected_cpu_no_cuda` | `cpu` | `[]` | `null` | `0` |
| `auto`, CPU-only artifact | none | `cuda_not_compiled` | `cpu` | `[]` | `null` | `0` |
| `auto`, unavailable evidence | driver-presence, enumeration, or ordinal mapping | `cuda_unavailable` | `cpu` | `[]` before inventory; otherwise observed inventory | `null` | `0` |
| `auto`, listed compatibility/architecture evidence | enumeration or mapped-device probe | `cuda_incompatible` | `cpu` | `[]` before inventory; otherwise observed inventory | `null` | `0` |
| `auto`, unknown, OOM, or allocation/provider failure | enumeration or mapped-device probe | `probe_failed` | `cpu` | `[]` before inventory; otherwise observed inventory | `null` | `70` |
| `auto`, selected device allocation/provider probe succeeds | enumeration + mapped-device probe | `selected_cuda` | selected `cuda:N` | observed inventory | matching UUID | `0` |
| forced `cuda:N`, CUDA not compiled | none | `cuda_not_compiled` | `null` | `[]` | `null` | `65` |
| forced `cuda:N`, unavailable evidence | driver-presence, enumeration, or ordinal mapping | `cuda_unavailable` | `null` | `[]` before inventory; otherwise observed inventory | `null` | `65` |
| forced `cuda:N`, listed compatibility/architecture evidence | enumeration or mapped-device probe | `cuda_incompatible` | `null` | `[]` before inventory; otherwise observed inventory | `null` | `65` |
| forced `cuda:N`, unknown, OOM, or allocation/provider failure | enumeration or mapped-device probe | `probe_failed` | `null` | `[]` before inventory; otherwise observed inventory | `null` | `70` |
| forced `cuda:N`, selected device allocation/provider probe succeeds | enumeration + mapped-device probe | `selected_cuda` | selected `cuda:N` | observed inventory | matching UUID | `0` |
| malformed, legacy, or otherwise invalid policy | none | `invalid_policy` | `null` | `[]` | `null` | `70` |

Forced CUDA never becomes a CPU report. Invalid policy invokes no CUDA provider
code.

The normative text output is exactly this newline-terminated sequence; `device=`
repeats once per ordered inventory member:

```text
doctor gpu
policy=<JSON string>
cuda_compiled=<true|false>
status=<status>
effective_device=<cpu|cuda:N|null>
reason=<reason|null>
devices=<decimal count>
device={"visible_ordinal":N,"uuid":"...","name":"...","compute_capability":"..."|null}
selected_uuid=<UUID|null>
```

### Other database-free & integrity doctor verbs

- **`doctor platform`:** Schema `fathomdb.doctor.platform.v1`
  (`platform_class`: `tegra | arm64_sbsa | generic_aarch64 | non_aarch64 | unknown`,
  `tegra_family`, `sbsa_capable`, `l4t_release`, `reason`). Exits `0` on
  classification, `70` on `unknown` (never `65`).
- **`doctor reranker-gpu`:** Schema `fathomdb.doctor.reranker-gpu.v1`,
  `subsystem: "reranker"`, reads `FATHOMDB_RERANK_DEVICE`. Exits `0` / `65` /
  `70`; never attests embedding or SQLite paths.
- **`doctor cuda-allocator` & GPU pool flags:** Schema
  `fathomdb.doctor.cuda-allocator.v1` (`built`, `module_load_init`, `pool_mode`,
  `pool_mode_source`, `path`, `reason`, `pool_max_size_bytes`,
  `pool_max_size_source`, `release_threshold`, `pool_release_threshold_source`,
  `cuda_context_state`). `doctor gpu`, `doctor reranker-gpu`, and
  `doctor cuda-allocator` accept `--cuda-pool <auto|on|off>`,
  `--cuda-pool-max-size <bytes|<n>G|<n>M>` (`>= 32 MiB`), and
  `--cuda-pool-release-threshold <0|max>` (invalid usage exits `2`).
- **`doctor cuda-libraries`:** Schema `fathomdb.doctor.cuda-libraries.v1`
  (`built`, `built_major`, `libraries` for `driver`/`cublas`/`cublasLt`/`curand`/`nvrtc`,
  `refusal`, `maps`). Exits `70` on refused library, else `0`.
- **`doctor data-plane-integrity`:** Runs five read-only checks
  (`dependency_chain`, `active_searchable_orphans`, `projection_generation`,
  `mutation_readiness`, `edge_endpoint_integrity` emitting
  `dangling_edge_endpoint` / `cross_scope_edge_endpoint`; `check-integrity`
  emits `E_DANGLING_EDGE_ENDPOINT` / `E_CROSS_SCOPE_EDGE_ENDPOINT`) using
  hardened canonical lock + `immutable=1` without `Engine::open`. Supports
  bounded resumable paging via `--resume <cursor>` (emitting opaque
  `nextCursor` when truncated) and full offline streaming via `--unbounded`
  (mutually exclusive with `--resume` and `--max-work`).
  Schema `fathomdb.doctor.data-plane-integrity.v1` (top-level `schemaVersion`,
  `status`, and nested `report`: `{ schemaVersion, readBoundary: { schemaVersion,
  effectiveAtEpochS, observedWriteBoundary, dependencyGeneration,
  projectionGenerationId }, checkCounts, checkedCount, findings, complete,
  nextCursor? }`); errors use `FDB_DATA_PLANE_INTEGRITY`.
  Exits `0` / `65` / `70` / `71`.
- **`doctor verify-export <path> [--json]`:** Verifies a backup or `safe-export`
  artifact offline without opening an `Engine`. Rejects symlinks and non-regular
  files, enforces `dev`/`ino`/`len` TOCTOU stability across streaming `64 KiB`
  SHA-256 verification (against `<path>.sha256` sidecar) and read-only
  `immutable=1` `PRAGMA quick_check == "ok"`. Success JSON payload:
  `verb: "verify-export"`, `status: "ok"`, `path`, `sha256`, `bytes`,
  `schema_version`, `integrity`; failure JSON payload: `verb`, `status`
  (`"corrupt"` / `"error"`), `path`, `code`, `message`. Exits `0` on verified
  match, `65` on hash/integrity mismatch, `70` on I/O or symlink/path refusal.
- **`doctor compact [--max-pages <n>] [--json] <db_path>`:** Offline Day-2
  incremental compaction (`PRAGMA incremental_vacuum(N)` in `<= 256`-page chunks
  and `PRAGMA wal_checkpoint(PASSIVE)`, never full `VACUUM`, preserving
  `secure_delete = ON`). Acquires hardened exclusive `.lock` and refuses
  symlinked database or sidecar files. Success JSON payload: `verb: "compact"`,
  `status: "ok"`, `db_path`, `auto_vacuum_mode`, `page_count_before`,
  `page_count_after`, `freelist_before`, `freelist_after`, `pages_reclaimed`,
  `wal_busy`, `wal_log`, `wal_checkpointed` (failure JSON payload: `verb`,
  `status`, `db_path`, `code`, `message`). Exits `0` on completion, `65` on
  corruption, `71` if `.lock` held, `70` on other errors.

## Recover root

```text
fathomdb recover --accept-data-loss
  [--truncate-wal] [--complete-erasures] [--rebuild-vec0] [--rebuild-projections]
  [--excise-source <id>] [--excise-collection <name> --excise-record-key <key>]
  [--json] <db_path>
```

Exit class `0 / 64 / 70 / 71`:

- `--truncate-wal`: Path-scoped locked recovery (`mode=rw`, no create) for
  Schema 40 stores; refuses rollback journals or non-current stores (`70`),
  returns `status: "done"` (`64`) or `"busy"` (`71`, `discarded_corrupt_wal: false`).
- `--complete-erasures`: Discharges pending physical closures and root/FTS debt
  (`status: "clean"` -> `0`, `"done"` -> `64`, `"busy"` -> `71`, owed telemetry
  sink obligation -> `70`).
- `--rebuild-projections`: Canonical regenerate workflow (no separate
  `fathomdb regenerate` verb).
- `--excise-source <id>` and `--excise-collection <name> --excise-record-key <key>`:
  CLI-only seams (`--excise-source` is the sole route for reserved `_`-prefixed
  namespaces like `_legacy:pre-0.8.20`; SDKs ship `purge`/`erase_source` for
  normal caller scopes).

## Migrate root (`37..=39 -> 40` standing multi-version chain)

`fathomdb migrate --backup-dir <dir> [--allow-current] [--json] <db_path>`
upgrades quiescent committed Schema `37`, `38`, or `39` stores offline to
Schema `40` (`S40-LEDGER`) in a single pre-chain backup (`Engine::open` stays
`CurrentOnly` by default; opt-in SDK migration requires explicit
`migrate=true` + `migrate_backup_dir` per [`ADR-0.8.34 #104`](../adr/ADR-0.8.34-standing-migration-and-day2-maintenance.md)):

1. Acquire hardened exclusive `<db>.lock` (`O_NOFOLLOW | O_CLOEXEC` /
   `FILE_ATTRIBUTE_REPARSE_POINT` refusal; `71` if held, `70` on symlink/non-regular)
   without initializing `.lock` during read-only preflights; refuse symlinked/non-regular
   `-journal` files and replay any non-empty regular hot `-journal` under `.lock`.
2. Admit `user_version` `37..=39` (`36-`, `41+`, or corrupt -> `70`; `40` ->
   `E_MIGRATE_ALREADY_CURRENT` exit `70`, or exit `0` with `status: "already_current"`
   under `--allow-current`). `--plan` / `--dry-run` exits `0` after Stage 2 leaving
   DB and `.lock` untouched.
3. Fail closed (`70`, `E_MIGRATE_PENDING_ERASURE`) on in-progress erasure
   obligations (`executing`/`sanitizing`/`finalizing`, closures, FTS/root debt,
   or telemetry redactions); unadmitted `phase = 'queued'` explicit-maintenance
   requests are preserved intact (`HITL-3`).
4. Fail closed (`70`, `E_MIGRATE_DANGLING_EDGES`) when active edges reference
   missing, non-active, or cross-scope endpoints (superseded-only active same-scope
   endpoints are admitted).
5. Validate `--backup-dir` (`canon_backup_dir != canonical_db.parent()`),
   initialize `.lock`, configure `secure_delete=ON`/`synchronous=FULL`/`foreign_keys=OFF`,
   checkpoint WAL (`TRUNCATE`, `71` if busy), check post-truncate free space, and
   write one atomic `.part` SHA-256-verified backup + `.sha256` receipt before DDL.
6. Apply each hop in `ENGINE_STEPS[seen..40]` inside its own atomic `BEGIN IMMEDIATE`
   transaction, recording transition lineage in `_fathomdb_schema_migrations`.
7. Checkpoint WAL, run `PRAGMA foreign_key_check`, verify `admit_current_database`,
   and run `check-integrity --full` (`0` clean, `65` post-upgrade findings with
   `backup_path` + `backup_sha256` preserved).

`fathomdb migrate --restore <backup.sqlite> [--json] <db_path>` verifies the
companion `.sha256` receipt, stages `<backup.sqlite>` to `<db_path>.restore.part`,
validates `PRAGMA integrity_check == "ok"` and `user_version > 0` on the staged
file *before* mutating `<db_path>`, unlinks stale `-wal`/`-shm`/`-journal`
sidecars under `.lock`, and atomically replaces `<db_path>`.

JSON schemas by mode:

- **Migrate (`--backup-dir`, `--allow-current`):** `verb: "migrate"`, `status`
  (`"ok" | "already_current" | "findings" | "error"`), `from_version`,
  `to_version: 40`, `db_path`, `completed_steps`, `projections_pending`,
  `queued_erasure_requests`, plus `backup_path`, `backup_sha256_path`,
  `backup_sha256`, `preflight`, `integrity`, and `findings` on `"ok"` / `"findings"`
  (omitted on `"already_current"`). On `"error"`, emits `verb`, `status: "error"`,
  `db_path`, `code`, `message`, `seen_version`, `completed_steps`, `failed_step`,
  `preflight`, `backup_path`, and `backup_sha256`.
- **Plan (`--plan` / `--dry-run`):** `verb: "migrate"`, `mode: "plan"`,
  `status` (`"plan" | "already_current"`), `db_path`, `from_version`,
  `to_version: 40`, `steps`, `projections_pending`, `estimated_backup_bytes`,
  `queued_erasure_requests`, and `preflight`.
- **Restore (`--restore`):** `verb: "migrate"`, `mode: "restore"`,
  `status: "ok"`, `db_path`, `backup_path`, `backup_sha256`,
  `restored_schema_version`, and `removed_sidecars`.
- **History (`fathomdb doctor migration-history`):** `verb: "migration-history"`,
  `status` (`"ok" | "error"`), `db_path`, `schema_version`, and `entries`
  (`[{to_version, from_version, step_id, step_checksum_sha256, applied_at_ms,
  fathomdb_version, backup_sha256, duration_ms, mode}]`, or `code`/`message` on
  error).
- **Verify export (`fathomdb doctor verify-export`):** `verb: "verify-export"`,
  `status` (`"ok" | "corrupt" | "error"`), `path`, `sha256`, `bytes`,
  `schema_version`, and `integrity` (`"ok"`) on success, or `code`/`message` on
  `corrupt` (`65`) / `error` (`70`).
- **Offline compact (`fathomdb doctor compact`):** `verb: "compact"`,
  `status` (`"ok" | "error"`), `db_path`, `auto_vacuum_mode`,
  `page_count_before`, `page_count_after`, `freelist_before`, `freelist_after`,
  `pages_reclaimed`, `wal_busy`, `wal_log`, and `wal_checkpointed` on success,
  or `code`/`message` on error (`65` corruption, `71` lock held, `70` other).

## Streaming logical export & import (`fathomdb export` / `fathomdb import`, `0.8.34` Slice 30)

`fathomdb export --out <dir_or_tar> [--include-vectors] [--include-audit] [--json] <db_path>`
and `fathomdb import --in <dir_or_tar> [--reuse-vectors] [--auto-vacuum incremental|none] [--json] <new_db_path>`
implement the streaming `fathomdb.logical-export/v2` Tier-C escape hatch (`SM-REQ-11`,
`PR-01`) over flat directories or zero-dependency POSIX USTAR `.tar` archives with
`<= 16 MiB` bounded streaming RSS overhead:

- **Exit codes:** `0` (`OK`), `66` (`EXPORT_FAILURE` — existing target, path collision,
  malformed container/USTAR/NDJSON, SHA-256 mismatch, embedder mismatch, I/O),
  `70` (`UNRECOVERABLE` — active or `phase = 'queued'` erasure obligation, wrong schema
  version, corrupt DB / non-empty `-journal` / malformed `-wal` / symlink `.lock`),
  `71` (`LOCK_HELD` — `.lock` held or `wal_checkpoint(TRUNCATE)` `busy != 0`).
- **`export --json` schema:** `{ verb: "export", status: "ok", db_path, out_path, container_kind: "dir"|"tar", format: "fathomdb.logical-export/v2", source_schema_version: 40, include_vectors, include_audit, file_count, total_bytes, manifest_sha256 }`
  (or `{ verb: "export", status: "error", code, message }`).
- **`import --json` schema:** `{ verb: "import", status: "ok", in_path, db_path, container_kind: "dir"|"tar", format: "fathomdb.logical-export/v2", target_schema_version: 40, auto_vacuum: "incremental"|"none", reused_vectors, vector_count, mean_vec_pinned, projections_pending, manifest_sha256 }`
  (or `{ verb: "import", status: "error", code, message }`).

## Python CLI distribution (`fathomdb-cli` / `fathomdb[cli]`)

Packaged in lockstep as standalone PyPI binary wheel `fathomdb-cli`
(`src/python-cli/pyproject.toml`, Maturin `bindings = "bin"`, `fathomdb` binary
only), exposed as optional extra `fathomdb[cli]` while keeping zero
`[project.scripts]` on base `fathomdb` (`AC-041`).
