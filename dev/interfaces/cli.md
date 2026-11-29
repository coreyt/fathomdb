---
title: CLI Public Interface
date: 2026-11-29
target_release: 0.8.32
desc: Current 0.8.32 operator CLI surface (doctor, recover, migrate, exit codes, JSON wrapping)
blast_radius: src/rust/crates/fathomdb-cli/src/lib.rs; dev/design/recovery.md; dev/design/errors.md
status: locked
---

# CLI Interface

Public CLI surface for the `0.8.32` operator binary (`fathomdb`). Recovery
semantics are owned by [`recovery.md`](../design/recovery.md); shared open,
erasure, and error theory live in [`contracts/open-config.md`](contracts/open-config.md),
[`contracts/erasure-maintenance.md`](contracts/erasure-maintenance.md), and
[`contracts/errors.md`](contracts/errors.md). This file owns command roots,
concrete flags, exit-code classes, and JSON output envelopes.

## Roots & output posture

- `fathomdb recover --accept-data-loss <sub-flag>...`
- `fathomdb doctor <verb> ...`
- `fathomdb migrate --backup-dir <dir> [--json] <db_path>`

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
| `66` | artifact export/materialization failure (`doctor safe-export`) | this file + [`recovery.md`](../design/recovery.md) |
| `70` | unrecoverable command, admission, or engine error | this file |
| `71` | lock-held (`DatabaseLocked`, `Closing`) or busy WAL checkpoint | this file + [`bindings.md`](../design/bindings.md) |

All runtime/open `EngineError` and `EngineOpenError` variants map to exit `70`,
except `EngineOpenError::DatabaseLocked` and `EngineError::Closing` (`71`).
Vector open refusals emit `code: "VectorEquivalenceMismatchError"` (with
`reason`) or `code: "VectorVerificationError"` (with `probeOrdinal`,
`causeCode`, `causeMessage`, `providerKind`, `providerError`) under exit `70`
([`contracts/open-config.md`](contracts/open-config.md)).

## Doctor verbs (`17` subcommands)

| Verb | Synopsis | Exit class |
| --- | --- | --- |
| `check-integrity` | `fathomdb doctor check-integrity [--quick] [--full] [--round-trip] [--pretty]` | `doctor-check-*` = 0 / 65 / 70 / 71 |
| `data-plane-integrity` | `fathomdb doctor data-plane-integrity [--check <kind>]... [--max-work <n>] [--max-findings <n>] [--json] <db_path>` | `0 / 65 / 70 / 71` |
| `safe-export` | `fathomdb doctor safe-export <out> [--manifest <path>]` | `0 / 66 / 70 / 71` |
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
  canonical lock + `immutable=1` without `Engine::open`. Schema
  `fathomdb.doctor.data-plane-integrity.v1`; errors use
  `FDB_DATA_PLANE_INTEGRITY`. Exits `0` / `65` / `70` / `71`.

## Recover root

```text
fathomdb recover --accept-data-loss
  [--truncate-wal] [--complete-erasures] [--rebuild-vec0] [--rebuild-projections]
  [--excise-source <id>] [--excise-collection <name> --excise-record-key <key>]
  [--json] <db_path>
```

Exit class `0 / 64 / 70 / 71`:

- `--truncate-wal`: Path-scoped locked recovery (`mode=rw`, no create) for
  Schema 39 stores; refuses rollback journals or non-current stores (`70`),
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

## Migrate root (`38 -> 39`, chained `37 -> 38 -> 39`)

`fathomdb migrate --backup-dir <dir> [--json] <db_path>` upgrades quiescent
committed Schema `38` (or chained `37 -> 38 -> 39`) stores offline to Schema
`39` (`Engine::open` never auto-migrates):

1. Acquire exclusive `<db>.lock` (`71` if held), refuse non-empty `-journal`,
   validate writable distinct `--backup-dir`.
2. Admit `user_version` `37` or `38` only (`36-`, `39`
   `E_MIGRATE_ALREADY_CURRENT`, `40+`, or corrupt -> `70`).
3. Fail closed (`70`, `E_MIGRATE_PENDING_ERASURE`) if any pending erasure
   closure/request/debt exists.
4. Fail closed (`70`, `E_MIGRATE_DANGLING_EDGES`) when `dangling_edge_endpoints > 0`
   (superseded-only same-scope endpoints are admitted).
5. Checkpoint WAL (`TRUNCATE`, `71` if busy) and write SHA-256-verified backup +
   `.sha256` receipt (`create_new`) before any DDL.
6. Run `STEP_39_SQL` (`S39-COMPOSITE` + 8-column `vec0` reshape + `user_version = 39`,
   preceded by `STEP_38_SQL` for `37`) in one atomic `BEGIN IMMEDIATE`
   transaction.
7. Checkpoint WAL, verify `admit_current_database`, and run
   `check-integrity --full` (`0` clean, `65` post-upgrade findings).

JSON emits `verb: "migrate"`, `status` (`"ok" | "findings" | "error"`),
`from_version`, `to_version: 39`, `db_path`, `backup_path`, `backup_sha256_path`,
`backup_sha256`, `preflight`, `integrity`, and `findings` (or `code`/`message`/
`seen_version` on error).

## Python CLI distribution (`fathomdb-cli` / `fathomdb[cli]`)

Packaged in lockstep as standalone PyPI binary wheel `fathomdb-cli`
(`src/python-cli/pyproject.toml`, Maturin `bindings = "bin"`, `fathomdb` binary
only), exposed as optional extra `fathomdb[cli]` while keeping zero
`[project.scripts]` on base `fathomdb` (`AC-041`).
