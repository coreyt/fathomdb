import type { NativeErasureStatus, NativeQueueResult, NativeCleanupResult } from "./maintenance.js";
// Native-binding loader. Resolves the running host to a napi-rs triple, then
// loads the compiled binding from either a local dev build
// (`fathomdb.<triple>.node`, produced by `napi build --platform`), the
// installed Jetson Tegra package on a confirmed classic Jetson Orin, or the
// published platform package selected by `platformPackageName`. When none is
// present, `loadPlatformBinding` throws a clear "unsupported platform" error
// (R-REL-4f) — never a silent runtime segfault. The platform-resolution logic
// lives in `./platform.ts` (side-effect-free, unit-tested independently of a
// built binding).

import { spawnSync } from "node:child_process";
import { accessSync, constants as fsConstants, existsSync, readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { loadPlatformBinding } from "./platform.js";
import type { SubscriberCallback } from "./index.js";

const require = createRequire(import.meta.url);
const here = dirname(fileURLToPath(import.meta.url));

// `napi build --platform` writes `<name>.<triple>.node` next to the
// package.json (cwd of the build script). Walk up from this file's compiled
// location to find a local dev binary before falling back to the published
// platform package.
const SEARCH_ROOTS = [
  join(here, ".."), // dist/src/ -> dist/
  join(here, "..", ".."), // dist/src/ -> dist/.. (pkg root)
  here, // co-located fallback
];

// glibc vs musl: napi-rs distinguishes these via the runtime report. A missing
// `glibcVersionRuntime` header means a musl host (Alpine et al.).
function hostIsMusl(): boolean {
  try {
    const report = process.report?.getReport?.() as
      { header?: { glibcVersionRuntime?: string } } | undefined;
    return report?.header?.glibcVersionRuntime == null;
  } catch {
    return false;
  }
}

function loadLocal(triple: string): unknown | null {
  for (const root of SEARCH_ROOTS) {
    const candidate = join(root, `fathomdb.${triple}.node`);
    if (existsSync(candidate)) {
      return require(candidate);
    }
  }
  return null;
}

function readPackageVersion(file: string): string | null {
  const version = (JSON.parse(readFileSync(file, "utf8")) as { version?: unknown }).version;
  return typeof version === "string" ? version : null;
}

// Resolves only the package manifest, never its `.node`, so a mismatched or
// non-selected platform package is never loaded.
function installedPackageVersion(pkg: string): string | null {
  try {
    return readPackageVersion(require.resolve(`${pkg}/package.json`));
  } catch {
    return null;
  }
}

function mainPackageVersion(): string {
  for (const root of [join(here, ".."), join(here, "..", "..")]) {
    const file = join(root, "package.json");
    try {
      const manifest = JSON.parse(readFileSync(file, "utf8")) as { name?: unknown; version?: unknown };
      if (manifest.name === "fathomdb" && typeof manifest.version === "string") {
        return manifest.version;
      }
    } catch {
      // Not this directory; keep walking toward the package root.
    }
  }
  return "unknown";
}

function tegraFamilySignal(): boolean {
  try {
    if (readFileSync("/proc/device-tree/compatible", "latin1").includes("nvidia,tegra")) {
      return true;
    }
  } catch {
    // Absent on hosts without a device tree; the L4T release file still counts.
  }
  return existsSync("/etc/nv_tegra_release");
}

// Same approved absolute paths and timeout as the Python co-install probe and
// the Jetson workflow preflight; PATH is never consulted.
const NVIDIA_SMI_CANDIDATES = ["/usr/bin/nvidia-smi", "/usr/sbin/nvidia-smi", "/usr/local/bin/nvidia-smi"];
const NVIDIA_SMI_TIMEOUT_MS = 2000;

function tegraGpuName(): string | null {
  const candidate = NVIDIA_SMI_CANDIDATES.find((path) => {
    try {
      accessSync(path, fsConstants.X_OK);
      return true;
    } catch {
      return false;
    }
  });
  if (candidate === undefined) {
    return null;
  }
  const result = spawnSync(candidate, ["--query-gpu=name", "--format=csv,noheader"], {
    encoding: "utf8",
    timeout: NVIDIA_SMI_TIMEOUT_MS,
    stdio: ["ignore", "pipe", "ignore"],
  });
  // A failed or timed-out probe is indeterminate, never a Tegra confirmation.
  if (result.error !== undefined || result.status !== 0) {
    return null;
  }
  return result.stdout;
}

function loadNative(): unknown {
  return loadPlatformBinding({
    platform: process.platform,
    arch: process.arch,
    isMusl: hostIsMusl(),
    loadLocal,
    requirePackage: (pkg: string) => require(pkg),
    installedPackageVersion,
    mainPackageVersion,
    tegraFamilySignal,
    tegraGpuName,
  });
}

interface NativeWriteReceipt {
  cursor: number;
  rowCursors: number[];
  danglingEdgeEndpoints: number;
}

export interface NativeSourceDependencyV1 {
  schemaVersion: number;
  dependencyId: string;
  sourceRevisionId: string;
  derivedRevisionId: string;
  registeredDependencyGeneration: string;
}

export interface NativeActuationReceiptV1 {
  schemaVersion: number;
  operationId: string;
  requestSha256: string;
  outcome: string;
  refusedOperationIndex?: number | null;
  refusedFieldPath?: string | null;
  reasonCodes: string[];
  affectedRevisionIds: string[];
  resultingWriteBoundary?: string | null;
  resultingDependencyGeneration?: string | null;
  pendingProjectionWriteCursors: string[];
  projectionGenerationId?: string | null;
  closureOperationIds: string[];
}

export interface NativeProjectionGenerationStatusV1 {
  schemaVersion: number;
  generationId: string;
  declarationSha256: string;
  origin: string;
  transitionBoundary: string;
  effectiveAtEpochS: number;
  observedBoundary: string;
  readyThrough: string;
  readiness: string;
  runtimeState: string;
  pendingCount: string;
  failedCount: string;
}

export interface NativeMutationProjectionStatusV1 {
  schemaVersion: number;
  operationId: string;
  writeCursor: string;
  generationId: string;
  effectiveAtEpochS: number;
  observedBoundary: string;
  readyThrough: string;
  readiness: string;
  runtimeState: string;
  pendingCount: string;
  failedCount: string;
}

export interface NativeDependencyListV1 {
  schemaVersion: number;
  items: NativeSourceDependencyV1[];
}

export interface NativeClosureStatusV1 {
  schemaVersion: number;
  closureOperationId: string;
  root: Record<string, string>;
  cause: string;
  phase: string;
  effectiveAtEpochS: string;
  admittedWriteBoundary: string;
  admittedDependencyGeneration: string;
  affectedCount: string;
  blockerCode?: string | null;
  proof?: Record<string, string | number | null> | null;
}

/** 0.8.20 Slice 5d (R-20-E4) — native `eraseSource` outcome. */
interface NativeEraseReport {
  sourceRef: string;
  nodesExcised: number;
  edgesExcised: number;
  projectionsInvalidated: number;
  completedPendingErasure: boolean;
}

/** 0.8.20 Slice 15d (R-20-PR) — native projection spec (flat FFI shape). */
export interface NativeProjectionSpec {
  name: string;
  roles: string[];
  fts: boolean;
  ftsTokenizer?: string | null;
  vector: boolean;
  vectorEmbedder?: string | null;
  /** Engine-set readiness: unavailable without a usable dense runtime. */
  vectorDenseReadiness?: string | null;
  /** 0.8.21 Slice 45 — declared literal body-member source path. */
  source?: string[] | null;
  /** 0.8.31 Slice 20 — target entity class (`"node"` or `"edge"`). */
  entityClass?: string | null;
  /** 0.8.31 Slice 20 — explicit opt-in custom node kinds enrolled for vector indexing. */
  vectorKinds?: string[] | null;
}

export interface NativePropertyEntry {
  key: string;
  valueType: string;
  stringVal?: string | null;
  intVal?: string | null;
  floatVal?: number | null;
  boolVal?: boolean | null;
}

export interface NativePropertyPredicateInput {
  key: string;
  op: string;
  valueType: string;
  stringVal?: string | null;
  intVal?: string | null;
  floatVal?: number | null;
  boolVal?: boolean | null;
}

export interface NativeOperationalCollectionInfo {
  name: string;
  kind: string;
  schemaJson: string;
  retentionJson: string;
  formatVersion: number;
  createdAt: number;
}

export interface NativeVisibilityStateV1 {
  schemaVersion: number;
  databaseId: string;
  generation: number;
  nonce: string;
  canonicalWriteBoundary: number;
  projectionCursor: number;
}

/** Strictly typed projection target scoped by `(entityClass, name)`. */
export interface NativeProjectionTarget {
  name: string;
  entityClass?: string | null;
}

/** 0.8.20 Slice 15d (R-20-PR) — native configure_projections diff. */
export interface NativeProjectionDelta {
  built: NativeProjectionTarget[];
  dropped: NativeProjectionTarget[];
  deferred: NativeProjectionTarget[];
  unchanged: boolean;
  // 0.8.20 Slice 22 (R-20-VC / TC-67) — node KINDS (not attribute names) the
  // vector writer can never commit. Empty, never absent.
  vectorUnsupportedKinds: string[];
}

/** Native shape of the pure Slice 22 projection-status facade. */
export interface NativeProjectionRuntimeStatusEntry {
  name: string;
  entityClass: string;
  denseReadiness: string;
}

/** Native shape before the TypeScript wrapper narrows the closed wire unions. */
export interface NativeProjectionRuntimeStatus {
  vectorCoverage: unknown;
  runtimeEmbedderAvailable: boolean;
  runtimeUnavailabilityReason: string;
  projections: NativeProjectionRuntimeStatusEntry[];
  vectorUnsupportedKinds: string[];
}

export interface NativeEmbeddingReadiness {
  state: string;
  usableEmbedder: boolean;
  pendingCount: number;
  affectedKinds: string[];
  code?: string | null;
  operation?: string | null;
  remediations: string[];
  documentationUrl?: string | null;
}

interface NativeSoftFallback {
  branch: string;
}

export interface NativeArmDegradation {
  arm: string;
  reason: string;
}

/** C-2 (0.8.19 / TC-8) — native typed id-space carrier (`{ space, value }`). */
interface NativeIdSpace {
  space: string;
  value: string;
}

interface NativeSearchHit {
  /** C-2 (0.8.19 / TC-8) — typed, non-null, id-space-total hit id. */
  id: NativeIdSpace;
  kind: string;
  body: string;
  score: number;
  branch: string;
  /**
   * G0 Phase-2 — source-document provenance (the `eraseSource` argument).
   * TC-31 (0.8.20): set on EVERY hit path, not just the graph arm; null/absent
   * only for a row with genuinely NULL provenance.
   */
  sourceId?: string | null;
  /** 0.8.5 (EXP-0) — CE score (sigmoid of the cross-encoder logit) for in-pool
   * reranked hits; null otherwise. */
  ceScore?: number | null;
  properties?: NativePropertyEntry[] | null;
}

interface NativeQueryTrace {
  queryChars: number;
  k: number;
  rerankDepth: number;
  poolN: number;
  alpha: number;
  useGraphArm: boolean;
  recency: boolean;
  embedderId: string;
  ceActive: boolean;
  vectorHits: number;
  textHits: number;
  graphHits: number;
  droppedEdgeHits: number;
  stopWordsSha256?: string;
}

export interface NativePerHitExplain {
  id: number;
  arm: string;
  vectorRank?: number | null;
  textRank?: number | null;
  graphRank?: number | null;
  fusedScore: number;
  ceScore?: number | null;
  blended: number;
  // 0.8.16 Slice 5 / F9 — node importance / edge confidence applied to this
  // hit's contribution (null = graceful-absent / neutral). Mirrors the N-API
  // `PerHitExplain` additive fields.
  importance?: number | null;
  confidence?: number | null;
  graphSeedSource?: string | null;
  graphHopDepth?: number | null;
  vectorCosine?: number | null;
  structural?: NativeStructuralInclusionV1;
}

interface NativeStructuralInclusionV1 {
  schemaVersion: number;
  inclusionState: string;
  projectionOrigin: string;
  dependencyState: string;
  lifecycleState: string;
  degradationCodes: string[];
}

interface NativeExplanation {
  trace: NativeQueryTrace;
  perHit: NativePerHitExplain[];
  correlationId?: string;
}

/** EP-17 snippet options; an omitted field takes the Rust default. */
export interface NativeSnippetOptions {
  maxBytes?: number;
  maxWindows?: number;
  headBytes?: number;
  highlights?: boolean;
  maxPointQueries?: number;
}

/** EP-17 snippet; ranges are `[start, end]` UTF-8 byte offsets. */
export interface NativeSnippetV1 {
  scoredBytes?: number | null;
  text: string;
  anchor: string;
  windows: number[][];
  spans: number[][];
  highlights: number[][];
  cut: boolean;
}

export interface NativeHint {
  action: string;
  reason: string;
  mode?: string | null;
  limit?: number | null;
  arm?: string | null;
  cause?: string | null;
}

export interface NativeSearchResult {
  projectionCursor: number;
  softFallback: NativeSoftFallback | null;
  results: NativeSearchHit[];
  /** 0.8.8 EXP-OBS (Slice 10) — opt-in explanation sidecar; null by default. */
  explanation?: NativeExplanation | null;
  /** Requested arms that did not run; absent or null when every arm ran. */
  degradations?: NativeArmDegradation[] | null;
  /** EP-17 snippet sidecar; absent or null unless requested. */
  snippets?: NativeSnippetV1[] | null;
  /** Opt-in agent search hints sidecar; absent or null unless requested. */
  hints?: NativeHint[] | null;
}

export interface NativeEvidenceSidecarEntryV1 {
  schemaVersion: number;
  resultIndex: number;
  artifactRevisionId: string;
  evidenceRef: string;
}

export interface NativeEvidenceSearchResultV1 {
  schemaVersion: number;
  searchResult: NativeSearchResult;
  evidence: NativeEvidenceSidecarEntryV1[];
}

export interface NativeEvidenceContributionV1 {
  schemaVersion: number;
  vectorRank?: number | null;
  textRank?: number | null;
  graphRank?: number | null;
  fusedScore: number;
  ceScore?: number | null;
  blendedScore: number;
  importance?: number | null;
  confidence?: number | null;
}

export interface NativeEvidenceGraphOriginV1 {
  kind: string;
  edgeArtifactRevisionId?: string | null;
  hopCount?: number | null;
  seedSource?: string | null;
}

export interface NativeEvidenceProjectionOriginV1 {
  schemaVersion: number;
  artifactClass: string;
  representativeArm: string;
  projectionGenerationId: string;
  graphOrigin?: NativeEvidenceGraphOriginV1 | null;
}

export interface NativeResolvedEvidenceV1 {
  schemaVersion: number;
  logicalId?: string | null;
  artifactRevisionId: string;
  sourceId: string;
  sourceVersionId: string;
  sourceRevisionId: string;
  locator: {
    kind: string;
    startInclusive?: string | null;
    endExclusive?: string | null;
  };
  canonicalSourceBody: string;
  evidenceText: string;
  canonicalSourceHash: string;
  effectiveValidAt: number;
  artifactLifecycle: {
    kind: string;
    state?: string | null;
    superseded: boolean;
    validAtEffective?: boolean | null;
  };
  sourceLifecycleState: string;
  projectionOrigin: NativeEvidenceProjectionOriginV1;
  retrievalContribution: NativeEvidenceContributionV1;
  dependency?: NativeSourceDependencyV1 | null;
  properties?: NativePropertyEntry[] | null;
}

export interface NativeEvidenceResolveManyItemV1 {
  status: string;
  resolved?: NativeResolvedEvidenceV1 | null;
  reason?: string | null;
  fieldPath?: string | null;
}

export interface NativeSearchFilter {
  sourceType?: string;
  kind?: string;
  createdAfter?: number;
  status?: string;
  attributes?: string[][];
  propertyPredicates?: NativePropertyPredicateInput[];
}

export interface NativeGraphArmOptionsInput {
  graphSeed?: string;
  graphSeedK?: number;
  graphEdgeKinds?: string[];
  graphEdgePredicates?: NativePropertyPredicateInput[];
}

interface NativeMigrationStepReport {
  stepId: number;
  durationMs: number | null;
  failed: boolean;
}

interface NativeEmbedderIdentity {
  name: string;
  revision: string;
  dimension: number;
}

// Slice 30 (G2/G3) — native row shapes for the governed read.* namespace.
export interface NativeNodeRecord {
  logicalId: string;
  kind: string;
  body: string;
  writeCursor: number;
  properties?: NativePropertyEntry[] | null;
}

export interface NativeOperationalStateRecordV1 {
  schemaVersion: number;
  collection: string;
  recordKey: string;
  payload: string;
  schemaId?: string | null;
  writeCursor: number;
}

export interface NativePageRequestV1 {
  schemaVersion: number;
  limit: number;
  cursor?: string | null;
}

export interface NativeNodePageV1 {
  schemaVersion: number;
  items: NativeNodeRecord[];
  nextCursor?: string | null;
}

export interface NativeOperationalStatePageV1 {
  schemaVersion: number;
  items: NativeOperationalStateRecordV1[];
  nextCursor?: string | null;
}

/** 0.8.20 Slice 10b (R-20-RV / R-20-NV) — native read-view input. */
export interface NativeReadView {
  includeSuperseded?: boolean;
  includeInactive?: boolean;
  includeOutOfWindow?: boolean;
  validAsOf?: number;
}

export interface NativeReadContextV1 {
  schemaVersion: number;
  view: NativeReadView;
  eligibility: NativeSearchFilter;
}

export interface NativeFrozenReadContextV1 {
  schemaVersion: number;
  effectiveValidAt: number;
  context: NativeReadContextV1;
  token: string;
}

/**
 * 0.8.20 Slice 10b (R-20-NV) — native validity-boundary crossing.
 *
 * `becameValidAt`/`becameInvalidAt` are OPTIONAL: when the Rust `Option<i64>` is
 * `None` the property is ABSENT from the object, so reading it yields
 * `undefined` — it is NOT set to `null`.
 *
 * This is the measured behaviour of `napi-derive-backend` 1.0.75, which emits
 * this setter for every `Option<_>` field of a `#[napi(object)]` struct that is
 * NOT declared `use_nullable = true` (codegen/struct.rs, `obj_field_setters`):
 *
 *     if field_.is_some() { obj.set("field", field_)?; }
 *
 * i.e. `None` simply skips the `set`. Only `use_nullable = true` emits the
 * `else { obj.set(field, Null) }` branch, and NO struct in `fathomdb-napi` sets
 * it. The generic `impl ToNapiValue for Option<T>` (napi 2.16.17,
 * js_values.rs:218) DOES map `None → napi_get_null`, but object fields never
 * reach it — that impl governs bare returns and nested positions instead. That
 * distinction is what made the "napi renders None as null" reading wrong here.
 *
 * `NativeSearchHit.ceScore` is declared `?: number | null` for exactly the same
 * reason; the public `SearchHit.ceScore` reads `null` only because `index.ts`
 * normalises it with `?? null`. `read.ts` now does the same for these fields.
 */
export interface NativeBoundaryCrossing {
  node: NativeNodeRecord;
  becameValidAt?: number;
  becameInvalidAt?: number;
}

export interface NativeOpStoreRow {
  id: number;
  collection: string;
  recordKey: string;
  opKind: string;
  payload: string;
  schemaId: string | null;
  writeCursor: number;
}

export interface NativeReadCollectionOptions {
  afterId?: number;
  limit: number;
}

// EU-6 FIX-2: Wide native shape emitted by the napi-rs binding. napi-rs
// has no first-class tagged-union support, so every variant payload
// field is modelled here as `Option<T>` (collapsed to `T | null |
// undefined`). The canonical narrow public surface — the discriminated
// `EmbedderEvent` union — lives in `index.ts` and is built by
// `mapEmbedderEvent()` at the napi → SDK seam.
export interface NativeEmbedderEvent {
  kind: string;
  file?: string | null;
  url?: string | null;
  bytes?: number | null;
  sha256?: string | null;
  cachePath?: string | null;
  durationMs?: number | null;
  dim?: number | null;
  docCount?: number | null;
}

export interface NativeCudaAllocatorReport {
  path?: string | null;
  reason: string;
  poolMaxSizeBytes?: number | null;
  releaseThreshold?: string | null;
  moduleLoadInit: string;
  poolMode?: string | null;
  poolModeSource?: string | null;
  poolMaxSizeSource?: string | null;
  poolReleaseThresholdSource?: string | null;
}

export interface NativeCudaLibraryReport {
  library: string;
  openedAs: string;
  path?: string | null;
  version?: string | null;
  builtMajor: number;
}

export interface NativeCudaDeviceInfo {
  ordinal: number;
  uuid: string | null;
  name: string | null;
  driverVersion: string | null;
  computeCapability: string | null;
  cudaToolkitVersion: string | null;
  cudaAllocator?: NativeCudaAllocatorReport | null;
  cudaLibraries?: NativeCudaLibraryReport[];
}

export interface NativeCudaVisibleDevice {
  visibleOrdinal: number;
  uuid: string;
  name: string;
  computeCapability: string | null;
}

export interface NativeEffectiveEmbedDevice {
  kind: string;
  cudaDevice: NativeCudaDeviceInfo | null;
}

export interface NativeEmbedderDeviceResolution {
  requestedPolicy: string;
  cudaCompiled: boolean;
  effectiveDevice: NativeEffectiveEmbedDevice;
  visibleCudaDevices: NativeCudaVisibleDevice[];
  selectedCudaUuid: string | null;
  reason: string | null;
}

/** Discrete-device raw control for the global-free witness. */
export interface NativeGpuGlobalFreeMeasurement {
  kind: "global_free";
  controlAllocationRequestBytes: number;
  controlBlockCount: number;
  controlFreeBeforeBytes: number;
  controlFreeAfterBytes: number;
  controlDeltaBytes: number;
  soleGpuConsumerPrecondition: string;
}

/** Integrated-device live USED proof from its actual private pool. */
export interface NativeGpuPrivatePoolUsedMeasurement {
  kind: "private_pool_used";
  /** Checked uint64 context identity, kept as lossless decimal text. */
  contextId: string;
  poolIdentity: string;
  usedBeforeBytes: number;
  usedAfterBytes: number;
  deltaBytes: number;
  controlRequestBytes: number;
  controlBeforeBytes: number;
  controlLiveBytes: number;
  controlReleasedBytes: number;
  poolExclusivityPrecondition: string;
}

/** Exactly one current method-specific allocation proof. */
export type NativeGpuAllocationMeasurement = NativeGpuGlobalFreeMeasurement | NativeGpuPrivatePoolUsedMeasurement;

/** Current in-process witness; global values remain diagnostic on private pools. */
export interface NativeGpuAllocationWitness {
  schema: string;
  processId: number;
  deviceIntegrated: boolean;
  deviceOrdinalRequested: number;
  deviceOrdinalActual: number;
  deviceUuid: string;
  deviceName: string;
  computeCapability: string;
  freeBeforeBytes: number;
  freeAfterBytes: number;
  totalBytes: number;
  deltaBytes: number;
  deltaFloorBytes: number;
  embeddedVectorDim: number;
  measurement: NativeGpuAllocationMeasurement;
}

export interface NativeOpenReport {
  schemaVersionBefore: number;
  schemaVersionAfter: number;
  migrationSteps: NativeMigrationStepReport[];
  embedderWarmupMs: number;
  queryBackend: string;
  defaultEmbedder: NativeEmbedderIdentity;
  embedderDownloadMs: number | null;
  embedderEvents: NativeEmbedderEvent[];
  embedderMeanCenteringRequired: boolean;
  embedderMeanVecPinned: boolean;
  embedderDeviceResolution: NativeEmbedderDeviceResolution | null;
  rerankerDeviceResolution?: NativeEmbedderDeviceResolution | null;
  // 0.8.23 Slice 80.6 (D-80.6-6) — `null` means no witness was taken, never
  // "a witness measured nothing".
  embedderGpuAllocationWitness?: NativeGpuAllocationWitness | null;
  stopWordsSha256?: string;
  rerankerCompiled: boolean;
  cudaCompiled: boolean;
  rerankAvailable: boolean;
}

interface NativeCounterSnapshot {
  queries: number;
  writes: number;
  writeRows: number;
  adminOps: number;
  cacheHit: number;
  cacheMiss: number;
}

interface NativeEngineConfig {
  physicalErasurePolicy?: "autonomous" | "explicit_maintenance";
  syncMode?: "normal" | "full";
  embedderPoolSize?: number;
  schedulerRuntimeThreads?: number;
  provenanceRowCap?: number;
  embedderCallTimeoutMs?: number;
  slowThresholdMs?: number;
  cudaPool?: string;
  cudaPoolMaxSize?: number;
  cudaPoolReleaseThreshold?: string;
  queryStopWords?: { base?: string; extra?: readonly string[]; keep?: readonly string[] };
  scopePolicy?: { mode: string; readScopes?: readonly string[]; writeScope?: string | null };
}

// Slice 20 (G5/G6) — graph traversal result shapes.

export interface NativeExpandedNode {
  node: NativeNodeRecord;
  hopCount: number;
}

export interface NativeSearchExpandResult {
  searchHits: NativeSearchHit[];
  expanded: NativeExpandedNode[];
  allLogicalIds: string[];
  /** Requested search arms that did not run; absent or null when every arm ran. */
  degradations?: NativeArmDegradation[] | null;
}

// G11 (Slice 15) — BYO-LLM ingest receipt.
export interface NativeIngestWithExtractorReceipt {
  nodesWritten: number;
  edgesWritten: number;
  docsProcessed: number;
}

// G11 (Slice 15) — a document sent to the BYO-LLM extraction harness.
export interface NativeExtractDocument {
  sourceDocId: string;
  body: string;
}

// 0.8.12 Slice 15 (OPP-2) — BYO-LLM consolidation receipt.
export interface NativeConsolidateReceipt {
  clustersProcessed: number;
  edgesExamined: number;
  edgesKept: number;
  edgesInvalidated: number;
  edgesSuperseded: number;
}

// 0.8.12 Slice 15 (OPP-2) — one (subject, relation) axis to consolidate.
export interface NativeConsolidateAxis {
  subjectLogicalId: string;
  relation: string;
}

interface NativeEngineOpenOptions {
  engineConfig?: NativeEngineConfig;
  useDefaultEmbedder?: boolean;
  createIfMissing?: boolean;
  migrate?: boolean;
  migrateBackupDir?: string;
}

interface NativeAdminConfigureOptions {
  name: string;
  body: string;
}

export interface NativeRuntimeConfigureOptions {
  sqliteMode: "performance" | "diagnostics";
}

export interface NativeRuntimeConfiguration {
  sqliteMode: "performance" | "diagnostics";
}

export interface NativeRerankPassage {
  id: number;
  body: string;
  score: number;
}

export interface NativeRerankResult {
  id: number;
  score: number;
  ceScore?: number | null;
}

export interface NativeErasureMaintenance {
  reattachOriginalErasureSink(ticket: string, path: string): Promise<void>;
  completePhysicalErasure(ticket: string): Promise<NativeCleanupResult>;
  queuePhysicalErasure(selector: unknown, key: string): Promise<NativeQueueResult>;
  close(): Promise<string>;
}

export interface NativeWriteOptions {
  endpointValidation?: string | null;
}

export interface NativeBackupReport {
  path: string;
  sha256: string;
  bytes: number;
  schemaVersion: number;
}

export interface NativeCompactReport {
  autoVacuumMode: string;
  pageCountBefore: number;
  pageCountAfter: number;
  freelistBefore: number;
  freelistAfter: number;
  pagesReclaimed: number;
  walBusy: number;
  walLog: number;
  walCheckpointed: number;
}

export interface NativeEngine {
  queuePhysicalErasure(selector: unknown, key: string): Promise<NativeQueueResult>;
  physicalErasureStatus(ticket: string): Promise<NativeErasureStatus | null>;
  withdrawQueuedErasure(ticket: string): Promise<string>;
  physicalErasurePolicy(): string;
  beginErasureMaintenance(acquisitionWaitMs: number): Promise<NativeErasureMaintenance>;
  write(batch: unknown[]): Promise<NativeWriteReceipt>;
  writeWithOptions(batch: unknown[], options?: NativeWriteOptions | null): Promise<NativeWriteReceipt>;
  actuate(request: unknown): Promise<NativeActuationReceiptV1>;
  registerSourceDependency(request: unknown): Promise<NativeSourceDependencyV1>;
  dependenciesForSource(request: unknown): Promise<NativeDependencyListV1>;
  dependencyForDerived(request: unknown): Promise<NativeSourceDependencyV1 | null>;
  readDependencyClosure(request: unknown): Promise<NativeClosureStatusV1 | null>;
  // OPP-12 Phase-1 (0.8.19 Slice 10) — lifecycle verbs.
  transition(logicalId: string, toState: string, reason?: string | null): Promise<void>;
  purge(logicalId: string): Promise<void>;
  // 0.8.20 Slice 5d (R-20-E4) — provenance-addressed erasure.
  eraseSource(sourceId: string): Promise<NativeEraseReport>;
  // 0.8.20 Slice 15d (R-20-PR) — projection registry.
  configureProjections(
    specs: NativeProjectionSpec[],
    drop?: NativeProjectionTarget[] | null,
  ): Promise<NativeProjectionDelta>;
  readProjections(): Promise<NativeProjectionSpec[]>;
  readProjectionStatus(): Promise<NativeProjectionRuntimeStatus>;
  readProjectionGenerationStatus(): Promise<NativeProjectionGenerationStatusV1>;
  readMutationProjectionStatus(request: unknown): Promise<NativeMutationProjectionStatusV1>;
  readEmbeddingReadiness(): Promise<NativeEmbeddingReadiness>;
  freezeReadContext(context: NativeReadContextV1): Promise<NativeFrozenReadContextV1>;
  validateFrozenReadContext(context: NativeFrozenReadContextV1): Promise<void>;
  graphExpand(requestJson: string): Promise<string>;
  traceDependency(
    rootRevisionId: string,
    direction: string,
    context: NativeFrozenReadContextV1,
    maxRelations?: number,
    maxWorkUnits?: number,
  ): Promise<string>;
  searchFrozen(
    query: string,
    context: NativeFrozenReadContextV1,
    rerankDepth?: number,
    useGraphArm?: boolean,
    alpha?: number,
    poolN?: number,
    explain?: boolean,
    limit?: number,
    snippet?: NativeSnippetOptions,
    graphOptions?: NativeGraphArmOptionsInput,
    hints?: boolean,
  ): Promise<NativeSearchResult>;
  searchWithEvidence(
    query: string,
    context: NativeFrozenReadContextV1,
    rerankDepth?: number,
    useGraphArm?: boolean,
    alpha?: number,
    poolN?: number,
    includeExplanation?: boolean,
    limit?: number,
    graphOptions?: NativeGraphArmOptionsInput,
    hints?: boolean,
  ): Promise<NativeEvidenceSearchResultV1>;
  resolveEvidence(
    evidenceRef: string,
    context: NativeFrozenReadContextV1,
  ): Promise<NativeResolvedEvidenceV1>;
  resolveEvidenceMany(
    schemaVersion: number,
    evidenceRefs: string[],
    context: NativeFrozenReadContextV1,
  ): Promise<NativeEvidenceResolveManyItemV1[]>;
  resolveGraphEvidence(
    evidenceRef: string,
    context: NativeFrozenReadContextV1,
  ): Promise<string>;
  searchExpandFrozen(
    query: string,
    context: NativeFrozenReadContextV1,
    depth: number,
    limit?: number,
  ): Promise<NativeSearchExpandResult>;
  search(
    query: string,
    filter?: NativeSearchFilter,
    rerankDepth?: number,
    useGraphArm?: boolean,
    alpha?: number,
    poolN?: number,
    explain?: boolean,
    // Optional lifecycle and validity view. Omitted means active,
    // non-superseded rows valid at query time. Existence flags compose
    // independently; unavailable dense history reports vector soft fallback.
    view?: NativeReadView,
    limit?: number,
    snippet?: NativeSnippetOptions,
    graphOptions?: NativeGraphArmOptionsInput,
    hints?: boolean,
  ): Promise<NativeSearchResult>;
  // 0.8.18 Slice 5 (#5 vector-equivalence probe) — text-only/FTS-only path +
  // degraded-state observability.
  searchTextOnly(
    query: string,
    view?: NativeReadView,
    limit?: number,
    filter?: NativeSearchFilter,
    snippet?: NativeSnippetOptions,
  ): Promise<NativeSearchResult>;
  searchProjectedText(
    query: string,
    name: string,
    filter?: NativeSearchFilter,
    view?: NativeReadView,
    limit?: number,
  ): Promise<NativeSearchResult>;
  close(): Promise<void>;
  drain(timeoutMs: number): Promise<void>;
  counters(): NativeCounterSnapshot;
  openReport(): NativeOpenReport;
  setProfiling(enabled: boolean): void;
  setSlowThresholdMs(value: number): void;
  attachSubscriber(callback: SubscriberCallback): void;
  // G11 (Slice 15) — BYO-LLM ingest.
  ingestWithExtractor(
    cmd: string[],
    documents: NativeExtractDocument[],
  ): Promise<NativeIngestWithExtractorReceipt>;
  // 0.8.12 Slice 15 (OPP-2) — BYO-LLM consolidation over the same transport.
  consolidateWithProvider(
    cmd: string[],
    axes: NativeConsolidateAxis[],
  ): Promise<NativeConsolidateReceipt>;
  // 0.8.6 Slice 10 — read-path embed primitive (Py↔TS parity for Engine.embed).
  embed(text: string): Promise<number[]>;
  backup(outPath: string): Promise<NativeBackupReport>;
  compact(maxPages?: number): Promise<NativeCompactReport>;
  // 0.8.8 Slice 15 (OPP-9) — opt-in local telemetry capture. enable/record are
  // async (napi `async fn`); lastTelemetryQueryId is a sync getter.
  enableTelemetry(sinkPath: string): Promise<void>;
  lastTelemetryQueryId(): string | null;
  recordFeedback(
    queryId: string,
    relevantIds: number[],
    irrelevantIds: number[],
    labelSource: string,
  ): Promise<void>;
  // EU-6 test-hooks-gated seam. Present only when the napi binding is
  // built with `--features test-hooks`; the TS surface forwards calls
  // unconditionally and the runtime fails fast if absent.
  requestedEngineConfigForTest?(): NativeEngineConfig;
  bindingConnectionInventoryForTest?(): Promise<string>;
  configureVectorKindForTest?(kind: string): Promise<void>;
  writeVectorForTest?(kind: string, text: string): Promise<void>;
  setLegacyProjectionSearchSubobjectsForTest?(name: string): Promise<void>;
}

export interface NativeModule {
  Engine: {
    open(path: string, options?: NativeEngineOpenOptions): Promise<NativeEngine>;
  };
  /** Module-level CLS-pooled batch embedder (Python: `embed_batch_cls`). */
  embedBatchCls(texts: string[]): Promise<number[][]>;
  /** Explicitly release module model caches; rejects with FDB_OVERLOADED while busy. */
  releaseModels(): Promise<void>;
  /** 0.8.28 Slice 41 — context pack JSON wire (wrapped by `packContext`). */
  packContextJson(request: string): string;
  encodeRoundBodyJson(parts: string): string;
  decodeRoundBodyJson(body: string): string;
  /** EP-17 pure snippet selector (Python: `snippet_for`). */
  snippetFor(body: string, spans: number[][], options?: NativeSnippetOptions): NativeSnippetV1;
  /** Module-level standalone reranker (Python: `rerank`). */
  rerank(
    query: string,
    passages: NativeRerankPassage[],
    rerankDepth: number,
    alpha?: number,
    poolN?: number,
  ): Promise<NativeRerankResult[]>;
  adminConfigure(
    engine: NativeEngine,
    options: NativeAdminConfigureOptions,
  ): Promise<NativeWriteReceipt>;
  adminConfigureRuntime(options: NativeRuntimeConfigureOptions): NativeRuntimeConfiguration;
  // Slice 30 — governed read.* native fns (G2/G3).
  readGet(
    engine: NativeEngine,
    logicalId: string,
    view?: NativeReadView,
  ): Promise<NativeNodeRecord | null>;
  readGetMany(
    engine: NativeEngine,
    logicalIds: string[],
    view?: NativeReadView,
  ): Promise<(NativeNodeRecord | null)[]>;
  // 0.8.20 Slice 10b (R-20-NV).
  crossedBoundarySince(
    engine: NativeEngine,
    since: number,
    view?: NativeReadView,
  ): Promise<NativeBoundaryCrossing[]>;
  readCollection(
    engine: NativeEngine,
    collection: string,
    options: NativeReadCollectionOptions,
  ): Promise<NativeOpStoreRow[]>;
  readMutations(
    engine: NativeEngine,
    collection: string,
    options: NativeReadCollectionOptions,
  ): Promise<NativeOpStoreRow[]>;
  // Slice 35 (G4) — read.list with Predicate filter.
  readList(
    engine: NativeEngine,
    kind: string,
    predicates?: NativePredicateInput[],
    limit?: number,
    view?: NativeReadView,
  ): Promise<NativeNodeRecord[]>;
  // 0.8.11 Slice 40 (#17) — unified Filter → read.list backend.
  readListFilter(
    engine: NativeEngine,
    kind: string,
    terms?: NativeFilterTermInput[],
    limit?: number,
    view?: NativeReadView,
  ): Promise<NativeNodeRecord[]>;
  readCanonicalPage(
    engine: NativeEngine,
    kind: string,
    context: NativeFrozenReadContextV1,
    page: NativePageRequestV1,
  ): Promise<NativeNodePageV1>;
  readOperationalCollections(engine: NativeEngine): Promise<NativeOperationalCollectionInfo[]>;
  readOperationalCollectionInfo(
    engine: NativeEngine,
    name: string,
  ): Promise<NativeOperationalCollectionInfo | null>;
  readVisibilityState(engine: NativeEngine): Promise<NativeVisibilityStateV1>;
  readOperationalState(
    engine: NativeEngine,
    collection: string,
    recordKey: string,
    context?: NativeFrozenReadContextV1,
  ): Promise<NativeOperationalStateRecordV1 | null>;
  readOperationalStatePage(
    engine: NativeEngine,
    collection: string,
    context: NativeFrozenReadContextV1,
    page: NativePageRequestV1,
  ): Promise<NativeOperationalStatePageV1>;
  // Slice 20 — G5/G6 graph traversal fns.
  graphNeighbors(
    engine: NativeEngine,
    logicalId: string,
    depth: number,
    direction: string,
    view?: NativeReadView,
  ): Promise<NativeNodeRecord[]>;
  searchExpand(
    engine: NativeEngine,
    query: string,
    depth: number,
    sourceType?: string,
    kind?: string,
    createdAfter?: number,
    status?: string,
    searchLimit?: number,
    view?: NativeReadView,
  ): Promise<NativeSearchExpandResult>;
  forcePanicForTest?: () => void;
  forcePanicInAccessorForTest?: () => void;
}

/// G4 (Slice 35) — predicate input for `readList`. Mirrors `PredicateInput`
/// on the Rust side. The value is split into three optional fields to match
/// the napi `#[napi(object)]` struct with optional fields.
export interface NativePredicateInput {
  type: string;
  path: string;
  valueStr?: string | null;
  valueInt?: number | null;
  valueBool?: boolean | null;
}

/// 0.8.11 Slice 40 (#17) — one term of the unified `Filter` grammar. Mirrors the
/// napi `FilterTermInput` struct. `term` ∈ `{"source_type","kind",
/// "created_after","status","json"}`; the four shorthand terms set
/// `valueStr`/`valueInt`, the `json` term sets `predicate`.
export interface NativeFilterTermInput {
  term: string;
  valueStr?: string | null;
  valueInt?: number | null;
  predicate?: NativePredicateInput | null;
}

export const native = loadNative() as NativeModule;
