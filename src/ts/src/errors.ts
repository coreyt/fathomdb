// Single-rooted FathomDbError hierarchy for the TypeScript SDK.
//
// Layout owned by `dev/design/errors.md` § Binding-facing class matrix
// and `dev/design/bindings.md` § 3. Per-leaf payloads are typed object
// arguments; callers narrow with `instanceof`.
//
// The napi-rs binding cannot throw a Rust-defined JS class with a TS
// `instanceof` chain. Instead, it throws `Error` whose `message` is a
// JSON envelope `{ code, message, payload }`. `rethrowTyped` parses
// that envelope and constructs the matching leaf class so `instanceof
// FathomDbError` narrowing works on the TS side.

export class FathomDbError extends Error {
  constructor(message: string) {
    super(message);
    this.name = new.target.name;
  }
}

export class StorageError extends FathomDbError {}
export class ProjectionError extends FathomDbError {}
export class ProjectionGenerationError extends FathomDbError {
  readonly code = "FDB_PROJECTION_GENERATION";
  readonly reason: string;
  readonly fieldPath: string;

  constructor(message: string, reason: string, fieldPath: string) {
    super(message);
    this.reason = reason;
    this.fieldPath = fieldPath;
  }
}
export class VectorError extends FathomDbError {}
export class EmbedderError extends FathomDbError {}
export class SchedulerError extends FathomDbError {}
export class OpStoreError extends FathomDbError {}
export class WriteValidationError extends FathomDbError {}
export class SchemaValidationError extends FathomDbError {}
export class ProvenanceError extends FathomDbError {
  readonly code = "FDB_PROVENANCE";
  readonly reason: string;
  readonly fieldPath: string;

  constructor(message: string, reason: string, fieldPath: string) {
    super(message);
    this.reason = reason;
    this.fieldPath = fieldPath;
  }
}
export class DependencyError extends FathomDbError {
  readonly code = "FDB_DEPENDENCY";
  readonly reason: string;
  readonly fieldPath: string;

  constructor(message: string, reason: string, fieldPath: string) {
    super(message);
    this.reason = reason;
    this.fieldPath = fieldPath;
  }
}
export class DependencyClosureError extends FathomDbError {
  readonly code = "FDB_DEPENDENCY_CLOSURE";
  readonly reason: string;
  readonly fieldPath: string;

  constructor(message: string, reason: string, fieldPath: string) {
    super(message);
    this.reason = reason;
    this.fieldPath = fieldPath;
  }
}
export class ActuationError extends FathomDbError {
  readonly code = "FDB_ACTUATION";
  readonly reason: string;
  readonly fieldPath: string;

  constructor(message: string, reason: string, fieldPath: string) {
    super(message);
    this.reason = reason;
    this.fieldPath = fieldPath;
  }
}
export class OverloadedError extends FathomDbError {}
export class ClosingError extends FathomDbError {}

export class EmbedderNotConfiguredError extends EmbedderError {}
export interface EmbedDevicePolicyErrorPayload {
  kind: string;
  ordinal?: number;
}

export class EmbedDevicePolicyError extends EmbedderError {
  readonly code = "FDB_EMBED_DEVICE_POLICY";
  readonly kind: string;
  readonly ordinal?: number;

  constructor(message: string, payload: EmbedDevicePolicyErrorPayload) {
    super(message);
    this.kind = payload.kind;
    this.ordinal = payload.ordinal;
  }
}

export class RerankerDevicePolicyError extends EmbedderError {
  readonly code = "FDB_RERANKER_DEVICE_POLICY";
  readonly kind: string;
  readonly ordinal?: number;

  constructor(message: string, payload: EmbedDevicePolicyErrorPayload) {
    super(message);
    this.kind = payload.kind;
    this.ordinal = payload.ordinal;
  }
}

export interface CudaPoolExhaustedErrorPayload {
  ordinal: number;
  maxSizeBytes: number;
}

/**
 * The process allocates from a private CUDA memory pool on device `ordinal`,
 * and the pool reached its cap of `maxSizeBytes` (`CUDA_ERROR_OUT_OF_MEMORY`).
 * Raised by embedding and reranking under every device policy. The device
 * stays CUDA: a following request runs normally once memory is free.
 * `message` is the driver-side failure text.
 */
export class CudaPoolExhaustedError extends EmbedderError {
  readonly code = "FDB_CUDA_POOL_EXHAUSTED";
  readonly ordinal: number;
  readonly maxSizeBytes: number;

  constructor(message: string, payload: CudaPoolExhaustedErrorPayload) {
    super(message);
    this.ordinal = payload.ordinal;
    this.maxSizeBytes = payload.maxSizeBytes;
  }
}

export interface CudaContextLostErrorPayload {
  recordedContextId: string;
  currentContextId: string | null;
  driverError: string;
  operation: string;
}

/**
 * The CUDA context the process recorded is gone: no context is current
 * (`currentContextId` is `null`) or it was replaced. Context ids are 64-bit,
 * so they are decimal strings. `driverError` exposed the loss during
 * `operation`. CUDA cannot be used again in this process.
 */
export class CudaContextLostError extends EmbedderError {
  readonly code = "FDB_CUDA_CONTEXT_LOST";
  readonly recordedContextId: string;
  readonly currentContextId: string | null;
  readonly driverError: string;
  readonly operation: string;

  constructor(message: string, payload: CudaContextLostErrorPayload) {
    super(message);
    this.recordedContextId = payload.recordedContextId;
    this.currentContextId = payload.currentContextId;
    this.driverError = payload.driverError;
    this.operation = payload.operation;
  }
}

export interface CudaPrivateBuildRefusedErrorPayload {
  ordinal: number;
}

/**
 * The process allocates from a private CUDA memory pool, and building another
 * context on it for device `ordinal` failed for a reason other than exhaustion
 * or context loss. No context on another allocator is built in its place.
 * `message` is the build failure text.
 */
export class CudaPrivateBuildRefusedError extends EmbedderError {
  readonly code = "FDB_CUDA_PRIVATE_BUILD_REFUSED";
  readonly ordinal: number;

  constructor(message: string, payload: CudaPrivateBuildRefusedErrorPayload) {
    super(message);
    this.ordinal = payload.ordinal;
  }
}

export interface EmbedderRequiredErrorPayload {
  operation: string;
  state: string;
  remediations: string[];
  documentationUrl: string;
}

export class EmbedderRequiredError extends EmbedderError {
  readonly code = "FDB_EMBEDDER_REQUIRED";
  readonly operation: string;
  readonly state: string;
  readonly remediations: string[];
  readonly documentationUrl: string;

  constructor(message: string, payload: EmbedderRequiredErrorPayload) {
    super(message);
    this.operation = payload.operation;
    this.state = payload.state;
    this.remediations = payload.remediations;
    this.documentationUrl = payload.documentationUrl;
  }
}
export class KindNotVectorIndexedError extends VectorError {}

export interface DatabaseLockedErrorPayload {
  holderPid?: number;
}

export class DatabaseLockedError extends FathomDbError {
  readonly holderPid?: number;
  constructor(payload: DatabaseLockedErrorPayload = {}) {
    super(`database locked (holderPid=${payload.holderPid ?? "unknown"})`);
    this.holderPid = payload.holderPid;
  }
}

export interface DatabaseNotFoundErrorPayload {
  path?: string;
}

export class DatabaseNotFoundError extends FathomDbError {
  readonly path?: string;
  constructor(payload: DatabaseNotFoundErrorPayload = {}) {
    super(
      payload.path !== undefined
        ? `database not found at ${payload.path}`
        : "database not found",
    );
    this.path = payload.path;
  }
}

export interface CorruptionErrorPayload {
  kind: string;
  stage: string;
  recoveryHintCode: string;
  docAnchor: string;
}

export class CorruptionError extends FathomDbError {
  readonly kind: string;
  readonly stage: string;
  readonly recoveryHintCode: string;
  readonly docAnchor: string;
  constructor(payload: CorruptionErrorPayload) {
    super(`corruption ${payload.kind} at stage ${payload.stage} (${payload.recoveryHintCode})`);
    this.kind = payload.kind;
    this.stage = payload.stage;
    this.recoveryHintCode = payload.recoveryHintCode;
    this.docAnchor = payload.docAnchor;
  }
}

export class IncompatibleSchemaVersionError extends FathomDbError {}
export class MigrationError extends FathomDbError {
  readonly schemaVersionBefore?: number;
  readonly schemaVersionCurrent?: number;
  readonly stepId?: number;
  constructor(
    message: string,
    details?: {
      schemaVersionBefore?: number;
      schemaVersionCurrent?: number;
      stepId?: number;
    },
  ) {
    super(message);
    this.schemaVersionBefore = details?.schemaVersionBefore;
    this.schemaVersionCurrent = details?.schemaVersionCurrent;
    this.stepId = details?.stepId;
  }
}

export interface EmbedderIdentityMismatchPayload {
  storedName: string;
  storedRevision: string;
  suppliedName: string;
  suppliedRevision: string;
}

export class EmbedderIdentityMismatchError extends FathomDbError {
  readonly storedName: string;
  readonly storedRevision: string;
  readonly suppliedName: string;
  readonly suppliedRevision: string;
  constructor(payload: EmbedderIdentityMismatchPayload) {
    super(
      `embedder identity mismatch: stored ${payload.storedName}@${payload.storedRevision}, ` +
        `supplied ${payload.suppliedName}@${payload.suppliedRevision}`,
    );
    this.storedName = payload.storedName;
    this.storedRevision = payload.storedRevision;
    this.suppliedName = payload.suppliedName;
    this.suppliedRevision = payload.suppliedRevision;
  }
}

export interface EmbedderDimensionMismatchPayload {
  stored: number;
  supplied: number;
}

export class EmbedderDimensionMismatchError extends FathomDbError {
  readonly stored: number;
  readonly supplied: number;
  constructor(payload: EmbedderDimensionMismatchPayload) {
    super(
      `embedder vector dimension mismatch: stored ${payload.stored}, supplied ${payload.supplied}`,
    );
    this.stored = payload.stored;
    this.supplied = payload.supplied;
  }
}

// G11 (Slice 15) — BYO-LLM extraction harness protocol error.
export class ExtractorError extends FathomDbError {}

// 0.8.12 Slice 15 (OPP-2) — BYO-LLM consolidation harness protocol error.
export class ConsolidatorError extends FathomDbError {}

// G4 (Slice 35) — filter predicate construction error (non-allowlisted path).
export class InvalidFilterError extends FathomDbError {}

/** Frozen-read token, context, database, or bound-state refusal. */
export class FrozenReadError extends FathomDbError {
  readonly reason: string;
  readonly fieldPath: string;
  constructor(message: string, reason: string, fieldPath: string) {
    super(message);
    this.reason = reason;
    this.fieldPath = fieldPath;
  }
}

/** Evidence reference, authorization, provenance, or integrity refusal. */
export class EvidenceError extends FathomDbError {
  readonly reason: string;
  readonly fieldPath: string;
  constructor(message: string, reason: string, fieldPath: string) {
    super(message);
    this.reason = reason;
    this.fieldPath = fieldPath;
  }
}

/** Governed reciprocal dependency trace refusal. */
export class DependencyTraceError extends FathomDbError {
  static readonly code = "FDB_DEPENDENCY_TRACE";
  readonly reason: string;
  readonly fieldPath: string;
  constructor(message: string, reason: string, fieldPath: string) {
    super(message);
    this.reason = reason;
    this.fieldPath = fieldPath;
  }
}

export class GraphExpansionError extends FathomDbError {
  static readonly code = "FDB_GRAPH_EXPANSION";
  readonly code = GraphExpansionError.code;
  readonly reason: string;
  readonly fieldPath: string;

  constructor(message: string, reason: string, fieldPath: string) {
    super(message);
    this.reason = reason;
    this.fieldPath = fieldPath;
  }
}

/** Pagination cursor, selector, context, or operational-state refusal. */
export class PageError extends FathomDbError {
  readonly reason: string;
  readonly fieldPath: string;
  constructor(message: string, reason: string, fieldPath: string) {
    super(message);
    this.reason = reason;
    this.fieldPath = fieldPath;
  }
}

// Slice 20 — depth > 3 or other invalid argument (G5/G6).
export class InvalidArgumentError extends FathomDbError {}

// OPP-12 Phase-1 (0.8.19 Slice 10) — an illegal lifecycle `transition`/`purge`
// move. Parity-safe field names (S7): `fromState`/`toState` (never `from`, a
// reserved word in the Python peer), plus the legal target enumeration.
export interface IllegalTransitionPayload {
  fromState: string;
  toState: string;
  legal: string[];
}

export class IllegalTransitionError extends FathomDbError {
  readonly fromState: string;
  readonly toState: string;
  readonly legal: string[];
  constructor(message: string, payload: IllegalTransitionPayload) {
    super(message);
    this.fromState = payload.fromState;
    this.toState = payload.toState;
    this.legal = payload.legal;
  }
}

// OPP-12 Phase-1 (0.8.19 Slice 10) — a lifecycle verb addressed with a non-`l:`
// (`h:`/`p:`) id. Only the logical (`l:`) space is lifecycle-addressable.
export class NotLifecycleAddressableError extends FathomDbError {
  readonly idSpace: string;
  constructor(message: string, idSpace: string) {
    super(message);
    this.idSpace = idSpace;
  }
}

// 0.8.20 Slice 5b (R-20-E5) — an erasure verb (`purge` / `excise_source`)
// deleted its rows but could NOT complete the erasure AT REST: typically
// `wal_checkpoint(TRUNCATE)` stayed busy because a concurrent reader is pinning
// a WAL snapshot, so the erased bytes are still readable in the `-wal` file.
// Retryable — re-run the verb once the reader has finished. `stage` names the
// uncompleted step (`"wal_checkpoint"` / `"telemetry_redaction"`).
export class MaintenanceError extends FathomDbError {
  readonly code = "FDB_MAINTENANCE";
  constructor(message: string, readonly reason: string) { super(message); }
}

export class ErasureIncompleteError extends FathomDbError {
  readonly stage: string;
  readonly detail: string;
  constructor(message: string, stage: string, detail: string) {
    super(message);
    this.stage = stage;
    this.detail = detail;
  }
}

/** The open-time check found numeric vector divergence; open returns no Engine. */
export class VectorEquivalenceMismatchError extends FathomDbError {
  readonly reason: string;
  constructor(message: string, reason: string) {
    super(message);
    this.reason = reason;
  }
}

/** Stable cause of an open-time verification failure. */
export type VectorVerificationCauseCode =
  | "not_configured" | "saturated" | "queued_expired" | "started_timeout"
  | "provider" | "invalid_output" | "panic" | "invalid_state" | "closing" | "cancelled";

/** Open could not verify vectors; no Engine is returned. Provider payloads retain their leaf class. */
export class VectorVerificationError extends FathomDbError {
  readonly probeOrdinal: number;
  readonly causeCode: VectorVerificationCauseCode;
  readonly causeMessage: string;
  readonly providerKind: string | null;
  readonly providerError: EmbedderError | null;

  constructor(message: string, payload: {
    probeOrdinal: number;
    causeCode: VectorVerificationCauseCode;
    causeMessage: string;
    providerKind?: string | null;
    providerError?: EmbedderError | null;
  }) {
    super(message);
    this.probeOrdinal = payload.probeOrdinal;
    this.causeCode = payload.causeCode;
    this.causeMessage = payload.causeMessage;
    this.providerKind = payload.providerKind ?? null;
    this.providerError = payload.providerError ?? null;
    if (this.providerError !== null) this.cause = this.providerError;
  }
}

export class ScopeViolationError extends FathomDbError {
  static readonly code = "FDB_SCOPE_VIOLATION";
  readonly code = ScopeViolationError.code;
}

// 0.8.20 Slice 15d (R-20-PR) — `configureProjections` refused a destructive
// change to a live projection without an explicit `drop` (carries the
// projection `name` and the `delta` describing what would be lost).
export class ProjectionDestructiveError extends FathomDbError {
  readonly name: string;
  readonly delta: string;
  constructor(message: string, name: string, delta: string) {
    super(message);
    this.name = name;
    this.delta = delta;
  }
}

// Panic is a contract bug, not a typed engine outcome — intentionally
// NOT a FathomDbError subclass so callers that catch FathomDbError do
// not silently swallow it. Mirrors PyO3 PanicException in 11a.
export class FathomDbPanicError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "FathomDbPanicError";
  }
}

export class RuntimeConfigurationError extends FathomDbError {
  readonly reason: string;
  readonly requestedMode: string | null;
  readonly effectiveMode: string | null;
  readonly sqliteCode: number | null;

  constructor(
    message: string,
    options: {
      reason: string;
      requestedMode?: string | null;
      effectiveMode?: string | null;
      sqliteCode?: number | null;
    },
  ) {
    super(message);
    this.reason = options.reason;
    this.requestedMode = options.requestedMode ?? null;
    this.effectiveMode = options.effectiveMode ?? null;
    this.sqliteCode = options.sqliteCode ?? null;
  }
}

// ===== Typed-error rethrow ============================================

type ErrorCode =
  | "FDB_RUNTIME_CONFIGURATION"
  | "FDB_STORAGE"
  | "FDB_PROJECTION"
  | "FDB_PROJECTION_GENERATION"
  | "FDB_VECTOR"
  | "FDB_EMBEDDER"
  | "FDB_EMBED_DEVICE_POLICY"
  | "FDB_RERANKER_DEVICE_POLICY"
  | "FDB_EMBEDDER_NOT_CONFIGURED"
  | "FDB_EMBEDDER_REQUIRED"
  // 0.8.28 Slice 30 (R30-04) — the three CUDA pool kinds.
  | "FDB_CUDA_POOL_EXHAUSTED"
  | "FDB_CUDA_CONTEXT_LOST"
  | "FDB_CUDA_PRIVATE_BUILD_REFUSED"
  | "FDB_KIND_NOT_VECTOR_INDEXED"
  | "FDB_EMBEDDER_DIMENSION_MISMATCH"
  | "FDB_SCHEDULER"
  | "FDB_OP_STORE"
  | "FDB_WRITE_VALIDATION"
  | "FDB_SCHEMA_VALIDATION"
  | "FDB_OVERLOADED"
  | "FDB_CLOSING"
  | "FDB_DATABASE_LOCKED"
  | "FDB_DATABASE_NOT_FOUND"
  | "FDB_CORRUPTION"
  | "FDB_INCOMPATIBLE_SCHEMA_VERSION"
  | "FDB_MIGRATION"
  | "FDB_EMBEDDER_IDENTITY_MISMATCH"
  // G11 (Slice 15) — BYO-LLM extraction harness protocol error.
  | "FDB_EXTRACTOR"
  // 0.8.12 Slice 15 (OPP-2) — BYO-LLM consolidation harness protocol error.
  | "FDB_CONSOLIDATOR"
  | "FDB_PROVENANCE"
  | "FDB_DEPENDENCY"
  | "FDB_DEPENDENCY_CLOSURE"
  | "FDB_ACTUATION"
  // G4 (Slice 35) — filter predicate construction error.
  | "FDB_INVALID_FILTER"
  | "FDB_FROZEN_READ"
  | "FDB_EVIDENCE"
  | "FDB_DEPENDENCY_TRACE"
  | "FDB_GRAPH_EXPANSION"
  | "FDB_DATA_PLANE_INTEGRITY"
  | "FDB_PAGE"
  // Slice 20 — depth > 3 or invalid argument (G5/G6).
  | "FDB_INVALID_ARGUMENT"
  // 0.8.32 Slice 20 (WP-20D) — caller-scope boundary denial.
  | "FDB_SCOPE_VIOLATION"
  // 0.8.18 Slice 5 (#5 vector-equivalence probe) — query-time dense refusal.
  | "FDB_VECTOR_EQUIVALENCE_MISMATCH"
  | "FDB_VECTOR_VERIFICATION"
  // OPP-12 Phase-1 (0.8.19 Slice 10) — lifecycle-verb typed errors.
  | "FDB_ILLEGAL_TRANSITION"
  | "FDB_NOT_LIFECYCLE_ADDRESSABLE"
  // 0.8.20 Slice 5b (R-20-E5) — erasure verb could not finish at rest.
  | "FDB_MAINTENANCE"
  | "FDB_ERASURE_INCOMPLETE"
  // 0.8.20 Slice 15d (R-20-PR) — configure_projections destructive-change refusal.
  | "FDB_PROJECTION_DESTRUCTIVE"
  | "FDB_PANIC";

interface Envelope {
  code: ErrorCode;
  message: string;
  payload: Record<string, unknown> | null;
}

function parseEnvelope(raw: unknown): Envelope | null {
  if (typeof raw !== "string" || raw.length === 0 || raw[0] !== "{") {
    return null;
  }
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    return null;
  }
  if (parsed === null || typeof parsed !== "object") {
    return null;
  }
  const obj = parsed as Record<string, unknown>;
  if (typeof obj.code !== "string" || typeof obj.message !== "string") {
    return null;
  }
  return {
    code: obj.code as ErrorCode,
    message: obj.message,
    payload: (obj.payload as Record<string, unknown> | null) ?? null,
  };
}

function build(envelope: Envelope): Error {
  const p = envelope.payload ?? {};
  switch (envelope.code) {
    case "FDB_RUNTIME_CONFIGURATION":
      return new RuntimeConfigurationError(envelope.message, {
        reason: String(p.reason ?? ""),
        requestedMode: typeof p.requestedMode === "string" ? p.requestedMode : null,
        effectiveMode: typeof p.effectiveMode === "string" ? p.effectiveMode : null,
        sqliteCode: typeof p.sqliteCode === "number" ? p.sqliteCode : null,
      });
    case "FDB_STORAGE":
      return new StorageError(envelope.message);
    case "FDB_PROJECTION":
      return new ProjectionError(envelope.message);
    case "FDB_PROJECTION_GENERATION":
      return new ProjectionGenerationError(
        envelope.message,
        String(p.reason ?? ""),
        String(p.fieldPath ?? ""),
      );
    case "FDB_VECTOR":
      return new VectorError(envelope.message);
    case "FDB_EMBEDDER":
      return new EmbedderError(envelope.message);
    case "FDB_EMBED_DEVICE_POLICY":
      return new EmbedDevicePolicyError(envelope.message, {
        kind: String(p.kind ?? ""),
        ordinal: typeof p.ordinal === "number" ? p.ordinal : undefined,
      });
    case "FDB_RERANKER_DEVICE_POLICY":
      return new RerankerDevicePolicyError(envelope.message, {
        kind: String(p.kind ?? ""),
        ordinal: typeof p.ordinal === "number" ? p.ordinal : undefined,
      });
    case "FDB_EMBEDDER_NOT_CONFIGURED":
      return new EmbedderNotConfiguredError(envelope.message);
    case "FDB_CUDA_POOL_EXHAUSTED":
      return new CudaPoolExhaustedError(String(p.message ?? envelope.message), {
        ordinal: Number(p.ordinal ?? 0),
        maxSizeBytes: Number(p.maxSizeBytes ?? 0),
      });
    case "FDB_CUDA_CONTEXT_LOST":
      return new CudaContextLostError(envelope.message, {
        recordedContextId: String(p.recordedContextId ?? ""),
        currentContextId: typeof p.currentContextId === "string" ? p.currentContextId : null,
        driverError: String(p.driverError ?? ""),
        operation: String(p.operation ?? ""),
      });
    case "FDB_CUDA_PRIVATE_BUILD_REFUSED":
      return new CudaPrivateBuildRefusedError(String(p.message ?? envelope.message), {
        ordinal: Number(p.ordinal ?? 0),
      });
    case "FDB_EMBEDDER_REQUIRED":
      return new EmbedderRequiredError(envelope.message, {
        operation: String(p.operation ?? ""),
        state: String(p.state ?? ""),
        remediations: Array.isArray(p.remediations) ? p.remediations.map(String) : [],
        documentationUrl: String(p.documentationUrl ?? ""),
      });
    case "FDB_KIND_NOT_VECTOR_INDEXED":
      return new KindNotVectorIndexedError(envelope.message);
    case "FDB_EMBEDDER_DIMENSION_MISMATCH":
      return new EmbedderDimensionMismatchError({
        stored: Number(p.stored),
        supplied: Number(p.supplied),
      });
    case "FDB_SCHEDULER":
      return new SchedulerError(envelope.message);
    case "FDB_OP_STORE":
      return new OpStoreError(envelope.message);
    case "FDB_WRITE_VALIDATION":
      return new WriteValidationError(envelope.message);
    case "FDB_SCHEMA_VALIDATION":
      return new SchemaValidationError(envelope.message);
    case "FDB_PROVENANCE":
      return new ProvenanceError(
        envelope.message,
        String(p.reason ?? ""),
        String(p.fieldPath ?? ""),
      );
    case "FDB_DEPENDENCY":
      return new DependencyError(
        envelope.message,
        String(p.reason ?? ""),
        String(p.fieldPath ?? ""),
      );
    case "FDB_DEPENDENCY_CLOSURE":
      return new DependencyClosureError(
        envelope.message,
        String(p.reason ?? ""),
        String(p.fieldPath ?? ""),
      );
    case "FDB_ACTUATION":
      return new ActuationError(
        envelope.message,
        String(p.reason ?? ""),
        String(p.fieldPath ?? ""),
      );
    case "FDB_OVERLOADED":
      return new OverloadedError(envelope.message);
    case "FDB_CLOSING":
      return new ClosingError(envelope.message);
    case "FDB_DATABASE_LOCKED":
      return new DatabaseLockedError({
        holderPid: typeof p.holderPid === "number" ? p.holderPid : undefined,
      });
    case "FDB_DATABASE_NOT_FOUND":
      return new DatabaseNotFoundError({
        path: typeof p.path === "string" ? p.path : undefined,
      });
    case "FDB_CORRUPTION":
      return new CorruptionError({
        kind: String(p.kind ?? ""),
        stage: String(p.stage ?? ""),
        recoveryHintCode: String(p.recoveryHintCode ?? ""),
        docAnchor: String(p.docAnchor ?? ""),
      });
    case "FDB_INCOMPATIBLE_SCHEMA_VERSION":
      return new IncompatibleSchemaVersionError(envelope.message);
    case "FDB_MIGRATION":
      return new MigrationError(envelope.message, {
        schemaVersionBefore:
          typeof p.schemaVersionBefore === "number" ? p.schemaVersionBefore : undefined,
        schemaVersionCurrent:
          typeof p.schemaVersionCurrent === "number" ? p.schemaVersionCurrent : undefined,
        stepId: typeof p.stepId === "number" ? p.stepId : undefined,
      });
    case "FDB_EMBEDDER_IDENTITY_MISMATCH":
      return new EmbedderIdentityMismatchError({
        storedName: String(p.storedName ?? ""),
        storedRevision: String(p.storedRevision ?? ""),
        suppliedName: String(p.suppliedName ?? ""),
        suppliedRevision: String(p.suppliedRevision ?? ""),
      });
    case "FDB_EXTRACTOR":
      return new ExtractorError(envelope.message);
    case "FDB_CONSOLIDATOR":
      return new ConsolidatorError(envelope.message);
    case "FDB_INVALID_FILTER":
      return new InvalidFilterError(envelope.message);
    case "FDB_FROZEN_READ":
      return new FrozenReadError(
        envelope.message,
        String(p.reason ?? ""),
        String(p.fieldPath ?? ""),
      );
    case "FDB_EVIDENCE":
      return new EvidenceError(envelope.message, String(p.reason ?? ""), String(p.fieldPath ?? ""));
    case "FDB_DEPENDENCY_TRACE":
      return new DependencyTraceError(
        envelope.message,
        String(p.reason ?? ""),
        String(p.fieldPath ?? ""),
      );
    case "FDB_GRAPH_EXPANSION":
      return new GraphExpansionError(
        envelope.message,
        String(p.reason ?? ""),
        String(p.fieldPath ?? ""),
      );
    case "FDB_DATA_PLANE_INTEGRITY":
      return new FathomDbError(envelope.message);
    case "FDB_PAGE":
      return new PageError(envelope.message, String(p.reason ?? ""), String(p.fieldPath ?? ""));
    case "FDB_INVALID_ARGUMENT":
      return new InvalidArgumentError(envelope.message);
    case "FDB_SCOPE_VIOLATION":
      return new ScopeViolationError(envelope.message);
    case "FDB_VECTOR_VERIFICATION": {
      const providerEnvelope = p.providerError as Envelope | null | undefined;
      const providerError = providerEnvelope == null ? null : build(providerEnvelope);
      return new VectorVerificationError(envelope.message, {
        probeOrdinal: Number(p.probeOrdinal),
        causeCode: String(p.causeCode) as VectorVerificationCauseCode,
        causeMessage: String(p.causeMessage ?? ""),
        providerKind: typeof p.providerKind === "string" ? p.providerKind : null,
        providerError: providerError instanceof EmbedderError ? providerError : null,
      });
    }
    case "FDB_VECTOR_EQUIVALENCE_MISMATCH":
      return new VectorEquivalenceMismatchError(envelope.message, String(p.reason ?? ""));
    case "FDB_ILLEGAL_TRANSITION":
      return new IllegalTransitionError(envelope.message, {
        fromState: String(p.fromState ?? ""),
        toState: String(p.toState ?? ""),
        legal: Array.isArray(p.legal) ? p.legal.map((s) => String(s)) : [],
      });
    case "FDB_NOT_LIFECYCLE_ADDRESSABLE":
      return new NotLifecycleAddressableError(envelope.message, String(p.idSpace ?? ""));
    case "FDB_MAINTENANCE":
      return new MaintenanceError(envelope.message, String(p.reason ?? ""));
    case "FDB_ERASURE_INCOMPLETE":
      return new ErasureIncompleteError(
        envelope.message,
        String(p.stage ?? ""),
        String(p.detail ?? ""),
      );
    case "FDB_PROJECTION_DESTRUCTIVE":
      return new ProjectionDestructiveError(
        envelope.message,
        String(p.name ?? ""),
        String(p.delta ?? ""),
      );
    case "FDB_PANIC":
      return new FathomDbPanicError(envelope.message);
    default: {
      // Exhaustiveness — if ErrorCode union grows and switch arms
      // don't cover it, this branch becomes reachable and TS narrows
      // `envelope.code` to `never`, surfacing as a compile error.
      const _exhaustive: never = envelope.code;
      return new Error(`unrecognised error code: ${String(_exhaustive)}`);
    }
  }
}

/**
 * Re-raise a binding-thrown error as the corresponding TS leaf class.
 *
 * Errors not carrying the JSON envelope are rethrown unchanged so
 * non-binding errors (e.g. native panics from outside the catch
 * surface) reach the caller untouched.
 */
export function rethrowTyped(err: unknown): never {
  if (err instanceof Error) {
    const env = parseEnvelope(err.message);
    if (env !== null) {
      throw build(env);
    }
  }
  throw err;
}
