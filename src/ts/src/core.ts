// Private core owner for the TypeScript SDK package root.
import {
  write,
  writeWithOptions,
  registerSourceDependency,
  actuate,
  dependenciesForSource,
  dependencyForDerived,
  readDependencyClosure,
  transition,
  purge,
  eraseSource,
  ingestWithExtractor,
  consolidateWithProvider,
} from "./write.js";
import { configureProjections } from "./projection.js";
import {
  freezeReadContext,
  searchFrozen,
  searchExpandFrozen,
  search,
  searchTextOnly,
  searchProjectedText,
} from "./search.js";
import {
  traceDependency,
  searchWithEvidence,
  resolveEvidence,
  resolveEvidenceMany,
  resolveGraphEvidence,
} from "./evidence.js";
import { openReport } from "./open.js";
import { embed } from "./embedding.js";
import {
  enableTelemetry,
  lastTelemetryQueryId,
  recordFeedback,
  counters,
  setProfiling,
  setSlowThresholdMs,
  attachSubscriber,
} from "./instrumentation.js";
import { native, type NativeBackupReport, type NativeCompactReport, type NativeEngine } from "./binding.js";
import { intercept } from "./native-call.js";

/** Result of {@link Engine.backup}. */
export type BackupReport = NativeBackupReport;

/** Result of {@link Engine.compact}. */
export type CompactReport = NativeCompactReport;

import { validateFfiString } from "./validation.js";

import {
  LifecycleState,
  WriteOptions,
  WriteReceipt,
  SourceDependencyRegistrationV1,
  DependencySourceLookupV1,
  DependencyDerivedLookupV1,
  SourceDependencyV1,
  DependencyListV1,
  ClosureLookupV1,
  ClosureStatusV1,
  ActuationBatchV1,
  ActuationReceiptV1,
  EraseReport,
  IngestWithExtractorReceipt,
  ExtractDocument,
  ConsolidateReceipt,
  ConsolidateAxis,
} from "./write.js";

import { ProjectionSpec, ProjectionTarget, ProjectionDelta } from "./projection.js";
import {
  SearchFilter,
  ReadContextV1,
  FrozenReadContextV1,
  FrozenSearchOptions,
  BaseSearchOptions,
  SearchOptions,
  TextSearchOptions,
  SearchExpandOptions,
  Filter,
  SearchResult,
} from "./search.js";
import {
  DependencyTraceRequestV1,
  DependencyTraceResultV1,
  EvidenceSearchRequestV1,
  EvidenceResolveRequestV1,
  EvidenceResolveManyRequestV1,
  EvidenceResolveManyItemV1,
  EvidenceSearchResultV1,
  ResolvedEvidenceV1,
} from "./evidence.js";
import { OpenReport, CounterSnapshot, SubscriberCallback } from "./open.js";

import { intercept, interceptSync } from "./native-call.js";
import { ErasureMaintenance, type PhysicalErasurePolicy, type PhysicalErasureSelector,
  type QueueResult, type ErasureStatus, type WithdrawResult, erasureSelector, queueResult,
  erasureStatus } from "./maintenance.js";

import { SearchExpandResult, GraphEvidenceResolveRequestV1, ResolvedGraphEvidenceV1 } from "./graph.js";

export interface EngineConfig {
  /** Persisted scheduling. Unset honors reopen policy; new stores default autonomous. */
  readonly physicalErasurePolicy?: "autonomous" | "explicit_maintenance";
  /**
   * WAL durability sync mode (`ADR-0.8.32`). `undefined` resolves to `"normal"`
   * (`PRAGMA synchronous = NORMAL`); `"full"` sets `PRAGMA synchronous = FULL`.
   */
  readonly syncMode?: "normal" | "full";
  readonly embedderPoolSize?: number;
  readonly schedulerRuntimeThreads?: number;
  readonly provenanceRowCap?: number;
  readonly embedderCallTimeoutMs?: number;
  readonly slowThresholdMs?: number;
  /**
   * GPU memory pool mode; `undefined` leaves it to `FATHOMDB_POOL_MODE`,
   * else `"auto"`. One pool configuration holds per process: a later open
   * that sets any of the three `cudaPool*` settings to a different value
   * rejects with `InvalidArgumentError`; closing every engine does not reset
   * them.
   */
  readonly cudaPool?: "auto" | "on" | "off";
  /** GPU memory pool cap in bytes, at least 32 MiB (a safe integer). */
  readonly cudaPoolMaxSize?: number;
  /** GPU memory pool release threshold, `"0"` (default) or `"max"`. */
  readonly cudaPoolReleaseThreshold?: "0" | "max";
  /**
   * Query stop words for this engine; `undefined` is the built-in list. Fixed
   * at open, not stored in the database, and recorded as `stopWordsSha256` on
   * the open report and on explain traces.
   */
  readonly queryStopWords?: QueryStopWords;
  /** Caller-scope isolation policy bound at open (`undefined` = unscoped). */
  readonly scopePolicy?: ScopePolicy;
}

/** Caller-scope isolation policy bound at engine open (0.8.32 Slice 20 / Pin A). */
export type ScopePolicy =
  | { readonly mode: "unscoped" }
  | {
      readonly mode: "scoped";
      readonly readScopes: readonly string[];
      readonly writeScope?: string | null;
    };

function assertNoLoneUtf16Surrogates(value: string, label: string): void {
  for (let i = 0; i < value.length; i++) {
    const code = value.charCodeAt(i);
    if (code >= 0xd800 && code <= 0xdbff) {
      if (i + 1 >= value.length) {
        throw new TypeError(`${label} must not contain unpaired UTF-16 surrogates`);
      }
      const next = value.charCodeAt(i + 1);
      if (next < 0xdc00 || next > 0xdfff) {
        throw new TypeError(`${label} must not contain unpaired UTF-16 surrogates`);
      }
      i++;
    } else if (code >= 0xdc00 && code <= 0xdfff) {
      throw new TypeError(`${label} must not contain unpaired UTF-16 surrogates`);
    }
  }
}

/** Factory helpers matching Rust `ScopePolicy::{unscoped,single,read_only,read_write}`. */
export const ScopePolicy = {
  unscoped(): ScopePolicy {
    return Object.freeze({ mode: "unscoped" as const });
  },
  single(scope: string): ScopePolicy {
    if (typeof scope !== "string") {
      throw new TypeError("ScopePolicy.single scope must be a string");
    }
    assertNoLoneUtf16Surrogates(scope, "ScopePolicy.single scope");
    return Object.freeze({
      mode: "scoped" as const,
      readScopes: Object.freeze([scope]),
      writeScope: scope,
    });
  },
  readOnly(readScopes: readonly string[]): ScopePolicy {
    if (!Array.isArray(readScopes) || !readScopes.every((s) => typeof s === "string")) {
      throw new TypeError("ScopePolicy.readOnly readScopes must be an array of strings");
    }
    for (const s of readScopes) {
      assertNoLoneUtf16Surrogates(s, "ScopePolicy.readOnly readScopes entry");
    }
    return Object.freeze({
      mode: "scoped" as const,
      readScopes: Object.freeze([...readScopes]),
      writeScope: null,
    });
  },
  readWrite(readScopes: readonly string[], writeScope: string): ScopePolicy {
    if (!Array.isArray(readScopes) || !readScopes.every((s) => typeof s === "string")) {
      throw new TypeError("ScopePolicy.readWrite readScopes must be an array of strings");
    }
    for (const s of readScopes) {
      assertNoLoneUtf16Surrogates(s, "ScopePolicy.readWrite readScopes entry");
    }
    if (typeof writeScope !== "string") {
      throw new TypeError("ScopePolicy.readWrite writeScope must be a string");
    }
    assertNoLoneUtf16Surrogates(writeScope, "ScopePolicy.readWrite writeScope");
    return Object.freeze({
      mode: "scoped" as const,
      readScopes: Object.freeze([...readScopes]),
      writeScope,
    });
  },
} as const;

function snapshotScopePolicy(value: unknown): ScopePolicy {
  if (value === null || typeof value !== "object" || Array.isArray(value)) {
    throw new TypeError("engineConfig.scopePolicy must be an object");
  }
  const setting = value as Record<string, unknown>;
  const mode = setting.mode;
  if (mode !== "unscoped" && mode !== "scoped") {
    throw new TypeError("engineConfig.scopePolicy.mode must be unscoped or scoped");
  }
  const readScopes = setting.readScopes;
  const writeScope = setting.writeScope;
  if (mode === "unscoped") {
    if (
      (readScopes !== undefined && (!Array.isArray(readScopes) || readScopes.length > 0)) ||
      (writeScope !== undefined && writeScope !== null)
    ) {
      throw new TypeError("unscoped ScopePolicy cannot carry readScopes or writeScope");
    }
    return Object.freeze({ mode: "unscoped" as const });
  }
  if (!Array.isArray(readScopes) || !readScopes.every((s) => typeof s === "string")) {
    throw new TypeError("engineConfig.scopePolicy.readScopes must be an array of strings");
  }
  for (const s of readScopes) {
    assertNoLoneUtf16Surrogates(s, "engineConfig.scopePolicy.readScopes entry");
  }
  if (writeScope !== undefined && writeScope !== null && typeof writeScope !== "string") {
    throw new TypeError("engineConfig.scopePolicy.writeScope must be a string or null");
  }
  if (typeof writeScope === "string") {
    assertNoLoneUtf16Surrogates(writeScope, "engineConfig.scopePolicy.writeScope");
  }
  return Object.freeze({
    mode: "scoped" as const,
    readScopes: Object.freeze([...readScopes]),
    writeScope: writeScope === undefined ? null : writeScope,
  });
}

/**
 * Query stop words: `(base ∪ extra) \ keep`. `base` is `"fathomdb"` (the
 * built-in list, the default) or `"none"`. Each word is one lowercase
 * alphanumeric token, at most 64 characters, at most 256 per list, matched
 * exactly against the query's tokens before stemming and without diacritic
 * folding (`suggest` does not drop `suggests`). Every `keep` word must be in
 * `base` and no `extra` word may be; a violation rejects `Engine.open` with
 * `InvalidArgumentError` naming the field.
 */
export interface QueryStopWords {
  readonly base?: "fathomdb" | "none";
  readonly extra?: readonly string[];
  readonly keep?: readonly string[];
}

/** SHA-256 of the built-in query stop list (sorted, newline-joined). */
export const DEFAULT_STOP_WORDS_SHA256 =
  "ac9a853797f038a1d05302bb0ebca4ced9fab9f2b02e211148292d260d6e7367";

function snapshotQueryStopWords(value: unknown): QueryStopWords {
  if (value === null || typeof value !== "object" || Array.isArray(value)) {
    throw new TypeError("engineConfig.queryStopWords must be an object");
  }
  const setting = value as Record<string, unknown>;
  const base = setting.base;
  if (base !== undefined && base !== "fathomdb" && base !== "none") {
    throw new TypeError("engineConfig.queryStopWords.base must be fathomdb or none");
  }
  const words = (field: "extra" | "keep"): readonly string[] | undefined => {
    const list = setting[field];
    if (list === undefined) return undefined;
    if (!Array.isArray(list) || !list.every((word) => typeof word === "string")) {
      throw new TypeError(`engineConfig.queryStopWords.${field} must be an array of strings`);
    }
    return Object.freeze([...list]);
  };
  const snapshot: { base?: "fathomdb" | "none"; extra?: readonly string[]; keep?: readonly string[] } = {};
  if (base !== undefined) snapshot.base = base;
  const extra = words("extra");
  if (extra !== undefined) snapshot.extra = extra;
  const keep = words("keep");
  if (keep !== undefined) snapshot.keep = keep;
  return Object.freeze(snapshot);
}

export const ENGINE_CONFIG_LIMITS = {
  embedderPoolSize: [1, 64],
  schedulerRuntimeThreads: [1, 64],
  provenanceRowCap: [0, Number.MAX_SAFE_INTEGER],
  embedderCallTimeoutMs: [1, 0xffff_ffff],
  slowThresholdMs: [0, Number.MAX_SAFE_INTEGER],
  cudaPoolMaxSize: [33554432, Number.MAX_SAFE_INTEGER],
} as const;

const ENGINE_CONFIG_STRINGS = {
  physicalErasurePolicy: ["autonomous", "explicit_maintenance"],
  syncMode: ["normal", "full"],
  cudaPool: ["auto", "on", "off"],
  cudaPoolReleaseThreshold: ["0", "max"],
} as const;

export function snapshotEngineConfig(value: unknown): EngineConfig {
  if (value === undefined) return Object.freeze({});
  if (value === null || typeof value !== "object" || Array.isArray(value)) {
    throw new TypeError("engineConfig must be an object");
  }
  const config = { ...value } as Record<string, unknown>;
  for (const [field, [min, max]] of Object.entries(ENGINE_CONFIG_LIMITS)) {
    const requested = config[field];
    if (requested === undefined) continue;
    if (typeof requested !== "number") {
      throw new TypeError(`engineConfig.${field} must be a number`);
    }
    if (!Number.isSafeInteger(requested) || requested < min || requested > max) {
      throw new RangeError(`engineConfig.${field} must be a safe integer in ${min}..=${max}`);
    }
  }
  for (const [field, allowed] of Object.entries(ENGINE_CONFIG_STRINGS)) {
    const requested = config[field];
    if (requested === undefined) continue;
    if (typeof requested !== "string" || !(allowed as readonly string[]).includes(requested)) {
      throw new TypeError(`engineConfig.${field} must be one of ${allowed.join(", ")}`);
    }
  }
  if (config.queryStopWords !== undefined) {
    config.queryStopWords = snapshotQueryStopWords(config.queryStopWords);
  }
  if (config.scopePolicy !== undefined) {
    config.scopePolicy = snapshotScopePolicy(config.scopePolicy);
  }
  return Object.freeze(config) as EngineConfig;
}

export interface EngineOpenOptions {
  engineConfig?: EngineConfig;
  scopePolicy?: ScopePolicy;
  /**
   * EU-6: opt-in to the engine's pinned default embedder
   * (`fathomdb-bge-small-en-v1.5`). On first use, weights are downloaded
   * from HuggingFace and cached under `~/.cache/fathomdb/embedders/`.
   * `false` (the default) opens without an embedder; vector writes
   * then fail with `EmbedderNotConfiguredError`. Caller-supplied
   * custom embedders are deferred to a future release per
   * ADR-0.6.0-embedder-protocol Invariant 3.
   */
  useDefaultEmbedder?: boolean;
  /**
   * `EP-07`: create a fresh database if `path` does not exist or is zero-length
   * (default `true`). When `false`, opening a missing or zero-length path
   * throws `DatabaseNotFoundError` without creating database or lock files.
   */
  createIfMissing?: boolean;
  /**
   * `HITL-1`: opt-in offline schema migration before opening (default `false`).
   * When `true`, `migrateBackupDir` must also be provided or open fails closed.
   */
  migrate?: boolean;
  /**
   * `HITL-1`: explicit backup directory required when `migrate` is `true`.
   * Must not equal the live database's parent directory.
   */
  migrateBackupDir?: string;
}

export class Engine {
  readonly #native: NativeEngine;
  readonly config: EngineConfig;

  private constructor(inner: NativeEngine, config: EngineConfig) {
    this.#native = inner;
    this.config = config;
  }

  static async open(path: string, options: EngineOpenOptions = {}): Promise<Engine> {
    validateFfiString(path);
    // Read caller-owned accessors once so native open receives the validated snapshot.
    const requestedConfig = options.engineConfig;
    const requestedScopePolicy = options.scopePolicy;
    if (requestedScopePolicy !== undefined && requestedConfig?.scopePolicy !== undefined) {
      throw new TypeError(
        "Engine.open accepts scopePolicy on options or options.engineConfig, not both",
      );
    }
    const mergedConfig =
      requestedScopePolicy !== undefined
        ? { ...(requestedConfig ?? {}), scopePolicy: requestedScopePolicy }
        : requestedConfig;
    const config = snapshotEngineConfig(mergedConfig);
    const useDefaultEmbedder = options.useDefaultEmbedder;
    const createIfMissing = options.createIfMissing;
    if (createIfMissing !== undefined && typeof createIfMissing !== "boolean") {
      throw new TypeError("Engine.open option createIfMissing must be a boolean");
    }
    const migrate = options.migrate;
    if (migrate !== undefined && typeof migrate !== "boolean") {
      throw new TypeError("Engine.open option migrate must be a boolean");
    }
    const migrateBackupDir = options.migrateBackupDir;
    if (migrateBackupDir !== undefined) {
      if (typeof migrateBackupDir !== "string") {
        throw new TypeError("Engine.open option migrateBackupDir must be a string");
      }
      validateFfiString(migrateBackupDir);
    }
    const nativeConfig =
      mergedConfig === undefined
        ? undefined
        : config.scopePolicy?.mode === "scoped" && config.scopePolicy.writeScope === null
          ? {
              ...config,
              scopePolicy: {
                mode: config.scopePolicy.mode,
                readScopes: config.scopePolicy.readScopes,
              },
            }
          : config;
    const nativeOptions = nativeConfig === undefined
      ? { useDefaultEmbedder, createIfMissing, migrate, migrateBackupDir }
      : { useDefaultEmbedder, createIfMissing, migrate, migrateBackupDir, engineConfig: nativeConfig };
    const inner = await intercept(() => native.Engine.open(path, nativeOptions));
    return new Engine(inner, config);
  }

  /** Queue immutable intent. Accepted leaves existing read visibility unchanged. */
  async queuePhysicalErasure(selector: PhysicalErasureSelector, idempotencyKey: string): Promise<QueueResult> {
    const lowered = erasureSelector(selector);
    return queueResult(await intercept(() => this.#native.queuePhysicalErasure(lowered, idempotencyKey)));
  }

  /** Read one store-bound ticket; unknown/wrong-store tickets return null without scope. */
  async physicalErasureStatus(ticket: string): Promise<ErasureStatus | null> {
    const status = await intercept(() => this.#native.physicalErasureStatus(ticket));
    return status === null ? null : erasureStatus(status);
  }

  /** Withdraw Queued only; no physical success or active cancellation is implied. */
  async withdrawQueuedErasure(ticket: string): Promise<WithdrawResult> {
    return await intercept(() => this.#native.withdrawQueuedErasure(ticket)) as WithdrawResult;
  }

  /** Return persisted scheduling honored by this open incarnation. */
  physicalErasurePolicy(): PhysicalErasurePolicy {
    return interceptSync(() => this.#native.physicalErasurePolicy()) as PhysicalErasurePolicy;
  }

  /** Acquire exclusive service admission; wait does not limit active SQLite commands. */
  async beginErasureMaintenance(acquisitionWaitMs = 0): Promise<ErasureMaintenance> {
    if (!Number.isSafeInteger(acquisitionWaitMs) || acquisitionWaitMs < 0) {
      throw new RangeError("acquisitionWaitMs must be a nonnegative safe integer");
    }
    return new ErasureMaintenance(await intercept(() => this.#native.beginErasureMaintenance(acquisitionWaitMs)));
  }

  /**
   * Write a batch of items. `sourceId` is MANDATORY on every canonical item
   * (0.8.20 R-20-E3) — a row written without it can never be erased by
   * `eraseSource`. Every field below accepts BOTH the camelCase and the
   * snake_case spelling.
   *
   * A node item is `{ kind, body, sourceId, logicalId?, state?, reason?,
   * validFrom?, validUntil? }`; an edge item is `{ edge: { kind, from, to,
   * sourceId, ... } }`.
   *
   * `validFrom` / `validUntil` (0.8.20 Slice 15b, TC-34) author the node's
   * WORLD-TIME validity window as INTEGER epoch SECONDS. The window is
   * HALF-OPEN — `validFrom` is inclusive, `validUntil` is exclusive — and an
   * OMITTED bound means unbounded on that side, so omitting both (the default)
   * makes the node valid at every instant. Read it back with
   * `read.get`/`read.list`'s `validAsOf` view, or ask which nodes crossed a
   * boundary with `read.crossedBoundarySince`.
   *
   * Because the window is half-open, `validFrom >= validUntil` describes a
   * window no instant can satisfy; that pair is rejected with
   * `WriteValidationError` rather than silently stored. A non-integral bound
   * rejects with `WriteValidationError` too — it is never truncated or
   * coerced. One family for the whole write-validation boundary.
   *
   * **BREAKING (0.8.20 Slice 22, decision #18).** The unsatisfiable-window
   * pair used to reject with `InvalidArgumentError` (napi code
   * `FDB_INVALID_ARGUMENT`) carrying both bounds in `message`. It is now
   * `WriteValidationError` (`FDB_WRITE_VALIDATION`) with the fixed message
   * `"write validation error"` and `data: null` — the offending bounds are no
   * longer recoverable from the error, so validate the pair before calling.
   */
  async write(batch: unknown[] = []): Promise<WriteReceipt> { return write(this.#native, batch); }

  /**
   * Write a batch of items under explicit {@link WriteOptions}.
   *
   * Defaults to `endpointValidation: "strict"`, matching {@link Engine.write}.
   * Passing `{ endpointValidation: "bulk_non_strict" }` admits out-of-order
   * same-scope edges with truthful {@link WriteReceipt.danglingEdgeEndpoints}
   * counts while keeping cross-scope endpoint refusal (`ScopeViolationError`)
   * and all other batch invariants strict.
   */
  async writeWithOptions(batch: unknown[] = [], options?: WriteOptions): Promise<WriteReceipt> {
    return writeWithOptions(this.#native, batch, options);
  }

  /** Register one pinned dependency; exact replay is a no-op success. */
  async registerSourceDependency(
    request: SourceDependencyRegistrationV1,
  ): Promise<SourceDependencyV1> { return registerSourceDependency(this.#native, request); }

  /** Atomically apply a bounded set of caller-decided memory operations. */
  async actuate(request: ActuationBatchV1): Promise<ActuationReceiptV1> { return actuate(this.#native, request); }

  /** Return at most 100 dependencies in stable derived-revision order. */
  async dependenciesForSource(request: DependencySourceLookupV1): Promise<DependencyListV1> { return dependenciesForSource(this.#native, request); }

  /** Return the dependency for one derived revision, or `null`. */
  async dependencyForDerived(
    request: DependencyDerivedLookupV1,
  ): Promise<SourceDependencyV1 | null> { return dependencyForDerived(this.#native, request); }

  /** Return current closure status, or `null` for an absent opaque ID. */
  async readDependencyClosure(request: ClosureLookupV1): Promise<ClosureStatusV1 | null> { return readDependencyClosure(this.#native, request); }

  /**
   * OPP-12 Phase-1 (0.8.19 Slice 10) — `transition` lifecycle verb. Moves a
   * governed node between existence states per the engine-enforced
   * legal-transition table (promote `pending→active`, reject `pending→deleted`,
   * soft-delete `active→deleted`, undelete `deleted→active`). Promote/undelete
   * CLEAR `reason`; reject/soft-delete SET it. Keys on the bare `logicalId`
   * (`l:` only) — a non-`l:` id throws `NotLifecycleAddressableError`; an illegal
   * move throws `IllegalTransitionError`. Thin pass-through (no client logic).
   */
  async transition(
    logicalId: string,
    toState: LifecycleState,
    reason?: string | null,
  ): Promise<void> { return transition(this.#native, logicalId, toState, reason); }

  /**
   * OPP-12 Phase-1 (0.8.19 Slice 10) — `purge` lifecycle verb. Irreversible,
   * deleted-first, idempotent hard-erase of a governed node across every
   * row-owned target (all versions + FTS/vector shadows + touching edges,
   * cascade-removed). A SEPARATE verb from `transition` (NOT a recovery-denylist
   * name). Keys on the bare `logicalId` (`l:` only) — a non-`l:` id throws
   * `NotLifecycleAddressableError`; a non-`deleted` node throws
   * `IllegalTransitionError`.
   */
  async purge(logicalId: string): Promise<void> { return purge(this.#native, logicalId); }

  /**
   * 0.8.20 Slice 5d (R-20-E4) — the `eraseSource` lifecycle verb. Erases every
   * canonical row carrying `sourceId`, together with its row-owned projections
   * (FTS5, vec0, `search_index_v2`), and finishes the erasure at rest
   * (telemetry redaction + WAL truncation).
   *
   * The COMPANION to {@link Engine.purge}, not a duplicate of it. `purge`
   * addresses a *governed* node by `logicalId`; `eraseSource` addresses
   * *anonymous* content — rows written with no `logicalId`, which `purge`
   * cannot reach at all. Together they make every canonical row erasable from
   * the SDK alone, with no CLI on `PATH`.
   *
   * Idempotent: erasing an absent or already-erased source is a zero-count
   * success, so an interrupted erasure obligation can be retried without a
   * pre-check.
   *
   * Throws `WriteValidationError` for an empty, whitespace-only or reserved
   * (`_`-prefixed) `sourceId`. The engine's reserved namespace (`_engine:*`
   * substrate and the `_legacy:pre-0.8.20` migration cohort) is reachable ONLY
   * through the CLI recovery seam `fathomdb recover --excise-source`; a single
   * governed call against it would erase every pre-0.8.20 anonymous row.
   *
   * NOT a recovery-denylist name (`recover`/`restore`/`repair`/`fix`/`rebuild`),
   * so AC-041 is unaffected.
   */
  async eraseSource(sourceId: string): Promise<EraseReport> { return eraseSource(this.#native, sourceId); }

  /**
   * 0.8.20 Slice 15d (R-20-PR / C-1) — the `configureProjections` governed verb.
   * Declaratively apply projection declarations: the engine is the SOLE
   * projection authority and diffs `specs` against the durable registry,
   * backfilling the difference in one transaction. Cheap projections
   * (`filterable`, `searchable→FTS`) build same-transaction; `rankable` and the
   * `searchable→vector` sub-target are persisted-but-deferred (F9 / Slice 20).
   *
   * `drop` is EXPLICIT: omitting a live projection from `specs` does NOT drop
   * it; removal requires naming it in `drop`. A destructive change to a live
   * projection (a role removal or a tokenizer/embedder change) that is NOT in
   * `drop` throws a typed `FDB_PROJECTION_DESTRUCTIVE` error carrying
   * `{ name, delta }` — never silent data loss. Re-applying an unchanged spec
   * returns `{ unchanged: true }`.
   *
   * Pair with `read.projections` to inspect current state first.
   */
  async configureProjections(specs: ProjectionSpec[], drop?: ProjectionTarget[]): Promise<ProjectionDelta> { return configureProjections(this.#native, specs, drop); }

  /** Mint a restart-stable read context bound to this database state. */
  async freezeReadContext(context: ReadContextV1): Promise<FrozenReadContextV1> { return freezeReadContext(this.#native, context); }

  /** Trace one reciprocal registered dependency under a frozen context. */
  async traceDependency(request: DependencyTraceRequestV1): Promise<DependencyTraceResultV1> { return traceDependency(this.#native, request); }

  /**
   * Search under an Engine-authenticated frozen context. `explain: true` returns a
   * finalized nonempty correlation identity.
   */
  async searchFrozen(
    query: string,
    context: FrozenReadContextV1,
    options: FrozenSearchOptions = {},
  ): Promise<SearchResult> { return searchFrozen(this.#native, query, context, options); }

  /**
   * Attach one evidence reference per frozen hit. `includeExplanation: true`
   * finalizes the nested correlation identity.
   */
  async searchWithEvidence(request: EvidenceSearchRequestV1): Promise<EvidenceSearchResultV1> { return searchWithEvidence(this.#native, request); }

  /** Resolve exact source bytes under an equivalent frozen context. */
  async resolveEvidence(request: EvidenceResolveRequestV1): Promise<ResolvedEvidenceV1> { return resolveEvidence(this.#native, request); }

  /** Resolve a bounded batch (1..=50) of evidence references under one frozen context. */
  async resolveEvidenceMany(request: EvidenceResolveManyRequestV1): Promise<EvidenceResolveManyItemV1[]> { return resolveEvidenceMany(this.#native, request); }

  /** Resolve one exact artifact disclosed by frozen graph expansion. */
  async resolveGraphEvidence(
    request: GraphEvidenceResolveRequestV1,
  ): Promise<ResolvedGraphEvidenceV1> { return resolveGraphEvidence(this.#native, request); }

  /** Search and graph-expand on one frozen reader transaction. */
  async searchExpandFrozen(
    query: string,
    context: FrozenReadContextV1,
    depth: number,
    options: SearchExpandOptions = {},
  ): Promise<SearchExpandResult> { return searchExpandFrozen(this.#native, query, context, depth, options); }

  async search(
    query: string,
    filter?: SearchFilter | Filter,
    rerankDepth?: number,
    useGraphArm?: boolean,
    alpha?: number,
    poolN?: number,
    explain?: boolean,
    /**
     * 0.8.20 Slice 15b fix-2 (R-20-NV / R-20-RV) — optional validity view, the
     * same options object the five read verbs take. Omitted is the strict view:
     * active-only, non-superseded, and valid AT QUERY TIME. `{ includeOutOfWindow:
     * true }` returns hits whatever their `[validFrom, validUntil)` window;
     * `{ validAsOf: t }` evaluates validity at the bound instant `t`.
     *
     * `includeSuperseded` admits historical versions and `includeInactive`
     * admits inactive rows independently. Validity and source-dependency
     * restrictions still apply. Incomplete historical dense projections
     * report vector soft fallback. Use read.list to enumerate every version.
     */
    view?: SearchOptions,
  ): Promise<SearchResult> { return search(this.#native, query, filter, rerankDepth, useGraphArm, alpha, poolN, explain, view); }

  /**
   * 0.8.18 Slice 5 (#5 vector-equivalence probe) — the explicit text-only /
   * FTS-only search path. It does NOT embed the query and NEVER throws
   * `VectorEquivalenceMismatchError`. Deliberate provider-free opens retain this
   * path. It does not invoke vector
   * recall, CE reranking, or the graph arm. Matching node- and edge-body FTS
   * candidates are deterministically deduplicated by stored record and ranked before
   * `limit` is applied. `view.filter` is evaluated before candidate caps,
   * deduplication and ranking. Attributes are node-scoped; status/time require
   * existing vector metadata, with missing metadata failing to match.
   * For one immutable selection, query, filter and effective validity time,
   * smaller accepted limits are prefixes of larger limits; this does not extend
   * to hybrid search.
   */
  async searchTextOnly(query: string, view?: TextSearchOptions): Promise<SearchResult> { return searchTextOnly(this.#native, query, view); }

  /** Search exactly one declared `searchable` property-FTS projection. */
  async searchProjectedText(
    query: string,
    name: string,
    filter?: SearchFilter,
    view?: BaseSearchOptions,
  ): Promise<SearchResult> { return searchProjectedText(this.#native, query, name, filter, view); }

  async close(): Promise<void> {
    await intercept(() => this.#native.close());
  }

  async drain(timeoutMs: number): Promise<void> {
    await intercept(() => this.#native.drain(timeoutMs));
  }

  /**
   * G11 (Slice 15) — BYO-LLM ingest. Spawns an external extraction harness
   * speaking the `fathomdb.extract.v1` NDJSON-over-stdio protocol, sends
   * documents for extraction, and writes the resulting entities and fact-edges.
   *
   * @param cmd - argv to spawn (first element = program, rest = args).
   * @param documents - array of `{ sourceDocId, body }` objects to extract from.
   */
  async ingestWithExtractor(
    cmd: string[],
    documents: ExtractDocument[],
  ): Promise<IngestWithExtractorReceipt> { return ingestWithExtractor(this.#native, cmd, documents); }

  /**
   * 0.8.12 Slice 15 (OPP-2) — BYO-LLM consolidation / recency. Spawns a
   * caller-supplied harness speaking the `fathomdb.consolidate.v1`
   * NDJSON-over-stdio protocol (the SAME transport as `ingestWithExtractor`).
   * For each `{ subjectLogicalId, relation }` axis FathomDB assembles the
   * competing fact-edge cluster deterministically and applies the harness
   * verdicts as supersession/recency METADATA — edge bodies are never rewritten
   * and no row is ever deleted (ADR-0.8.12 §2.1).
   *
   * @param cmd - argv to spawn (first element = program, rest = args).
   * @param axes - array of `{ subjectLogicalId, relation }` axes to consolidate.
   */
  async consolidateWithProvider(
    cmd: string[],
    axes: ConsolidateAxis[],
  ): Promise<ConsolidateReceipt> { return consolidateWithProvider(this.#native, cmd, axes); }

  /**
   * Embed `text` with the engine's pinned default embedder
   * (`fathomdb-bge-small-en-v1.5`) and return the raw vector.
   *
   * Read-path primitive (mirror of the Python `Engine.embed`) for callers
   * that need vectors under the engine's own embedder identity (e.g.
   * coverage-index clustering) rather than a parallel, possibly-divergent
   * embedder. Rejects with `FDB_EMBEDDER_NOT_CONFIGURED` if the engine was
   * opened without an embedder (`useDefaultEmbedder: false`).
   */
  async embed(text: string): Promise<number[]> { return embed(this.#native, text); }

  /**
   * Materialize a hot, point-in-time SQLite backup at `outPath` without
   * acquiring the writer lock, writing its companion `<outPath>.sha256`.
   */
  async backup(outPath: string): Promise<BackupReport> {
    if (typeof outPath !== "string") {
      throw new TypeError("outPath must be a string");
    }
    validateFfiString(outPath);
    return intercept(() => this.#native.backup(outPath));
  }

  /**
   * Reclaim up to `maxPages` freelist pages incrementally without blocking
   * concurrent readers, followed by `PRAGMA wal_checkpoint(PASSIVE)`.
   */
  async compact(maxPages?: number): Promise<CompactReport> {
    if (maxPages !== undefined) {
      if (
        typeof maxPages !== "number"
        || !Number.isInteger(maxPages)
        || maxPages < 0
        || maxPages > 0xffff_ffff
      ) {
        throw new RangeError("maxPages must be an integer in 0..=4294967295");
      }
    }
    return intercept(() => this.#native.compact(maxPages));
  }

  /**
   * 0.8.8 Slice 15 (OPP-9) — enable opt-in local telemetry capture to a JSONL
   * `sinkPath`. Off by default; local file only (no egress). Once enabled, each
   * `search` records a query→result event keyed on the stable id, and
   * `recordFeedback` appends correlated agent labels. The query text and
   * `sourceId` are NEVER written (privacy, ADR §C).
   */
  async enableTelemetry(sinkPath: string): Promise<void> { return enableTelemetry(this.#native, sinkPath); }

  /**
   * 0.8.8 Slice 15 — the most-recent captured `queryId` (for `recordFeedback`),
   * or `null` when telemetry is off / no query has been captured yet.
   */
  lastTelemetryQueryId(): string | null { return lastTelemetryQueryId(this.#native); }

  /**
   * 0.8.8 Slice 15 — attach agent relevance labels for a previously captured
   * `queryId`. `relevantIds` / `irrelevantIds` are the stable identity carrier
   * (== `SearchHit.id`); `labelSource` is the caller-declared label origin
   * (e.g. `"agent:hermes"`). Rejects when telemetry is off.
   */
  async recordFeedback(
    queryId: string,
    relevantIds: number[],
    irrelevantIds: number[],
    labelSource: string,
  ): Promise<void> { return recordFeedback(this.#native, queryId, relevantIds, irrelevantIds, labelSource); }

  counters(): CounterSnapshot { return counters(this.#native); }

  openReport(): OpenReport { return openReport(this.#native); }

  setProfiling(enabled: boolean): void { return setProfiling(this.#native, enabled); }

  setSlowThresholdMs(value: number): void { return setSlowThresholdMs(this.#native, value); }

  attachSubscriber(callback: SubscriberCallback): void { return attachSubscriber(this.#native, callback); }

  /** @internal — handle to the napi-rs binding, used by `admin.configure`. */
  get _native(): NativeEngine {
    return this.#native;
  }
}
