"""Caller-visible result shapes for the FathomDB Python SDK.

Field names owned by `dev/interfaces/python.md` § Caller-visible data shapes.
"""

from __future__ import annotations

from collections.abc import Sequence
from dataclasses import dataclass, field
from typing import Generic, Literal, TypeVar, TypedDict, TypeGuard, Union

T = TypeVar("T")

#: Typed soft-fallback branch values per `dev/design/retrieval.md`.
#: ``"text_edge"`` added in Slice 15 (G11) for edge-body hits from
#: ``search_index_edges`` FTS or vector-projected edge facts. ``"graph_arm"``
#: added in 0.8.8 (Slice 10) to match Rust/TS — it surfaces via
#: ``PerHitExplain.arm`` (and, for graph-arm hits, ``SearchHit.branch``).
SoftFallbackBranch = Literal["vector", "text", "text_edge", "graph_arm"]
DegradationReason = Literal["embedder_absent", "embedder_timeout", "embedder_overloaded"]
#: Where a snippet's text comes from: the whole body, a window centred on
#: match spans, or the record start.
SnippetAnchor = Literal["whole", "match", "start"]
DependencyTraceDirectionV1 = Literal["to_source", "to_dependents"]
StructuralInclusionStateV1 = Literal["included", "degraded"]
StructuralProjectionOriginV1 = Literal[
    "synchronous_body_fts", "current_dense_generation", "graph_traversal"
]
StructuralDependencyStateV1 = Literal["not_applicable", "not_registered", "registered"]
StructuralLifecycleStateV1 = Literal["node_pending", "node_active", "node_deleted", "edge_valid"]
StructuralDegradationCodeV1 = Literal[
    "soft_fallback_text",
    "soft_fallback_text_edge",
    "projection_legacy_unverified",
    "projection_blocked",
    "projection_deferred",
    "graph_bound_reached",
]
TraversalDirection = Literal["outgoing", "incoming", "both"]
GraphSeedSourceV1 = Literal["query", "explicit"]
GraphReadModeV1 = Literal["current", "frozen"]
GraphProjectionOriginV1 = Literal[
    "not_applicable", "fresh", "legacy_unverified", "configuration", "rebuild"
]
GraphProjectionReadinessV1 = Literal[
    "not_applicable", "ready", "processing", "blocked", "deferred", "degraded"
]
GraphExpansionDegradationCodeV1 = Literal[
    "query_seed_text_fallback",
    "projection_legacy_unverified",
    "projection_processing",
    "projection_blocked",
    "projection_deferred",
    "projection_degraded",
]

#: Engine-set dense-projection readiness values. ``"unavailable"`` means an
#: absent runtime; ``"embedding"`` / ``"ready"`` apply
#: only with a usable runtime. ``"pending"`` is deliberately absent: it belongs
#: to the orthogonal admission axis, not readiness.
DenseReadiness = Literal["unavailable", "embedding", "ready"]

#: Reason an open engine session cannot use the shared dense runtime. ``"none"``
#: occurs exactly when :attr:`ProjectionRuntimeStatus.runtime_embedder_available`
#: is true.
ProjectionRuntimeUnavailabilityReason = Literal["none", "no_runtime"]
EmbeddingReadinessState = Literal["ready", "processing", "blocked"]
EmbeddingOperation = Literal["graph_edge_body_projection", "vector_projection"]

#: Projection-status dense readiness. ``"not_declared"`` is distinct from
#: ``"unavailable"``: it means the declaration has no effective
#: ``searchable→vector`` arm at all.
ProjectionStatusDenseReadiness = Literal["not_declared", "unavailable", "embedding", "ready"]

#: Scalar value stored in an inline property map or predicate.
PropertyValue = Union[str, int, float, bool]
#: Canonical typed property map keyed by property name.
PropertyMap = dict[str, PropertyValue]
#: Entity class targeted by a declared property projection.
PropertyEntityClass = Literal["node", "edge"]
#: Closed comparison operator for :class:`PropertyPredicate`.
PropertyComparisonOp = Literal["eq", "ne", "lt", "lte", "gt", "gte"]
#: Controls how the opt-in graph retrieval arm selects depth-0 BFS seeds.
GraphSeedMode = Literal["graph_fts", "fused_top_k", "both"]
#: Which seed source introduced a ``"graph_arm"`` hit.
GraphArmSeedSource = Literal["fused_top_k", "edge_fts", "entity_fts"]


@dataclass(frozen=True)
class PropertyPredicate:
    """Closed typed property predicate evaluated over declared properties."""

    key: str
    op: PropertyComparisonOp
    value: PropertyValue


@dataclass(frozen=True)
class OperationalCollectionInfo:
    """Registered operational-collection metadata returned by ``read.operational_collections``."""

    name: str
    kind: str
    schema_json: str
    retention_json: str
    format_version: int
    created_at: int


class WholeBodySourceLocator(TypedDict):
    """Exact locator covering the entire canonical source body."""

    kind: Literal["whole_body"]


class Utf8BytesSourceLocator(TypedDict):
    """Half-open UTF-8 byte locator with canonical decimal-string offsets."""

    kind: Literal["utf8_bytes"]
    start_inclusive: str
    end_exclusive: str


SourceLocator = Union[WholeBodySourceLocator, Utf8BytesSourceLocator]


class CanonicalHash(TypedDict):
    """SHA-256 of the entire canonical source revision's stored UTF-8 bytes."""

    algorithm: Literal["sha256"]
    digest_hex: str


class CanonicalWriteProvenanceV1(TypedDict):
    """Complete provenance for a canonical source node."""

    schema_version: Literal[1]
    role: Literal["canonical"]
    artifact_revision_id: str
    source_version_id: str


class DerivedWriteProvenanceV1(TypedDict):
    """Complete provenance for an artifact derived from a canonical source."""

    schema_version: Literal[1]
    role: Literal["derived"]
    artifact_revision_id: str
    source_version_id: str
    source_revision_id: str
    source_locator: SourceLocator
    canonical_source_hash: CanonicalHash


WriteProvenanceV1 = Union[CanonicalWriteProvenanceV1, DerivedWriteProvenanceV1]


class SourceDependencyRegistrationV1(TypedDict):
    """Closed request registering one immutable source dependency."""

    schema_version: Literal[1]
    dependency_id: str
    source_revision_id: str
    derived_revision_id: str


class DependencySourceLookupV1(TypedDict):
    """Closed source-side dependency lookup request."""

    schema_version: Literal[1]
    source_revision_id: str


class DependencyDerivedLookupV1(TypedDict):
    """Closed derived-side dependency lookup request."""

    schema_version: Literal[1]
    derived_revision_id: str


@dataclass(frozen=True)
class SourceDependencyV1:
    """One immutable dependency with its registration generation."""

    schema_version: int
    dependency_id: str
    source_revision_id: str
    derived_revision_id: str
    registered_dependency_generation: str


@dataclass(frozen=True)
class DependencyListV1:
    """Bounded, deterministically ordered dependency result."""

    schema_version: int
    items: tuple[SourceDependencyV1, ...]


class ClosureLookupV1(TypedDict):
    """Closed lookup for one opaque Engine-minted closure operation."""

    schema_version: Literal[1]
    closure_operation_id: str


@dataclass(frozen=True)
class ClosureProofV1:
    """Scalar zero-proof for a completed dependency closure."""

    schema_version: int
    proof_write_boundary: str
    current_active_dependent_nodes: str
    current_derived_edges: str
    view_eligible_dependents: str
    ownerless_projection_rows: str
    post_admission_registrations: str
    remaining_dependency_rows: str | None
    remaining_canonical_rows: str | None
    remaining_projection_rows: str | None
    remaining_receipt_reference_rows: str | None


@dataclass(frozen=True)
class ClosureStatusV1:
    """Current durable status of one dependency closure."""

    schema_version: int
    closure_operation_id: str
    root: dict[str, str]
    cause: str
    phase: str
    effective_at_epoch_s: str
    admitted_write_boundary: str
    admitted_dependency_generation: str
    affected_count: str
    blocker_code: str | None
    proof: ClosureProofV1 | None


class PutCanonicalNodeActuationV1(TypedDict):
    """Actuation operation storing a complete canonical node revision."""

    type: Literal["put_canonical_node"]
    record: dict[str, object]


class PutDerivedNodeActuationV1(TypedDict):
    """Actuation operation storing a complete derived node revision."""

    type: Literal["put_derived_node"]
    record: dict[str, object]


class PutDerivedEdgeActuationV1(TypedDict):
    """Actuation operation storing a complete derived edge revision."""

    type: Literal["put_derived_edge"]
    record: dict[str, object]


class RegisterSourceDependencyActuationV1(TypedDict):
    """Actuation operation registering one immutable dependency."""

    type: Literal["register_source_dependency"]
    dependency: SourceDependencyRegistrationV1


class _TransitionLifecycleActuationRequiredV1(TypedDict):
    type: Literal["transition_lifecycle"]
    logical_id: str
    expected_current_revision_id: str
    to_state: Literal["active", "deleted"]


class TransitionLifecycleActuationV1(_TransitionLifecycleActuationRequiredV1, total=False):
    """Revision-pinned lifecycle transition in an actuation batch."""

    reason: str | None


class PutLatestStateActuationV1(TypedDict):
    """Actuation operation upserting one `latest_state` operational checkpoint."""

    type: Literal["put_latest_state"]
    collection: str
    record_key: str
    payload_json: str


ActuationOperationV1 = Union[
    PutCanonicalNodeActuationV1,
    PutDerivedNodeActuationV1,
    PutDerivedEdgeActuationV1,
    RegisterSourceDependencyActuationV1,
    TransitionLifecycleActuationV1,
    PutLatestStateActuationV1,
]


class _ActuationBatchRequiredV1(TypedDict):
    schema_version: Literal[1]
    operation_id: str
    operations: list[ActuationOperationV1]


class ActuationBatchV1(_ActuationBatchRequiredV1, total=False):
    """Bounded, model-free, caller-decided atomic actuation request."""

    decision_policy_id: str | None
    expected_write_boundary: str | None


@dataclass(frozen=True)
class ActuationReceiptV1:
    """Compact terminal receipt for one actuation operation ID."""

    schema_version: int
    operation_id: str
    request_sha256: str
    outcome: Literal["committed", "committed_closure_pending", "refused"]
    refused_operation_index: int | None
    refused_field_path: str | None
    reason_codes: tuple[str, ...]
    affected_revision_ids: tuple[str, ...]
    resulting_write_boundary: str | None
    resulting_dependency_generation: str | None
    pending_projection_write_cursors: tuple[str, ...]
    projection_generation_id: str | None
    closure_operation_ids: tuple[str, ...]


ProjectionReadinessV1 = Literal["ready", "processing", "blocked", "degraded"]
ProjectionRuntimeStateV1 = Literal["absent", "usable"]
ProjectionGenerationOriginV1 = Literal["fresh", "legacy_unverified", "configuration", "rebuild"]


@dataclass(frozen=True)
class ProjectionGenerationStatusV1:
    """Current serving-generation identity and physical dense completeness."""

    schema_version: int
    generation_id: str
    declaration_sha256: str
    origin: ProjectionGenerationOriginV1
    transition_boundary: str
    effective_at_epoch_s: int
    observed_boundary: str
    ready_through: str
    readiness: ProjectionReadinessV1
    runtime_state: ProjectionRuntimeStateV1
    pending_count: str
    failed_count: str


class MutationProjectionStatusRequestV1(TypedDict):
    """Point request for a pending cursor named by an actuation receipt."""

    schemaVersion: Literal[1]
    operationId: str
    writeCursor: str
    expectedGenerationId: str


@dataclass(frozen=True)
class MutationProjectionStatusV1:
    """Physical completion state for one receipt-owned projection cursor."""

    schema_version: int
    operation_id: str
    write_cursor: str
    generation_id: str
    effective_at_epoch_s: int
    observed_boundary: str
    ready_through: str
    readiness: ProjectionReadinessV1
    runtime_state: ProjectionRuntimeStateV1
    pending_count: str
    failed_count: str


@dataclass(frozen=True)
class ProjectionRuntimeStatusEntry:
    """One declared projection's current dense status.

    Entries are sorted by ``(name, entity_class)``. The engine currently has a
    shared dense pipeline, so effective vector declarations repeat its
    corpus-wide readiness rather than claiming unsupported per-projection
    progress.
    """

    name: str
    dense_readiness: ProjectionStatusDenseReadiness
    entity_class: PropertyEntityClass = "node"


@dataclass(frozen=True)
class StoredHeadCoverageProfile:
    """Stored default embedder identity; dimension retains its numeric contract."""

    key: Literal["default"]
    name: str
    revision: str
    dimension: int


@dataclass(frozen=True)
class StoredHeadCoverageFraction:
    """Exact unreduced share with a positive denominator."""

    numerator: int
    denominator: int


@dataclass(frozen=True)
class StoredHeadCoverageAvailable:
    """Committed attributable mapped-head facts, including retained history."""

    profile: StoredHeadCoverageProfile
    records: int
    known_records: int
    unknown_records: int
    truncated_known_records: int
    known_body_bytes: int
    unrepresented_known_bytes: int
    unattributed_heads: int
    truncated_known_share: StoredHeadCoverageFraction | None
    unrepresented_known_byte_share: StoredHeadCoverageFraction | None
    population: Literal["stored_mapped_spans"] = "stored_mapped_spans"
    status: Literal["available"] = "available"


@dataclass(frozen=True)
class StoredHeadCoverageUnavailable:
    """No matching committed capture; contains no numeric coverage facts."""

    profile: StoredHeadCoverageProfile
    reason: Literal["cache_cold", "state_changed"]
    population: Literal["stored_mapped_spans"] = "stored_mapped_spans"
    status: Literal["unavailable"] = "unavailable"


StoredHeadCoverageV1 = Union[StoredHeadCoverageAvailable, StoredHeadCoverageUnavailable]


@dataclass(frozen=True)
class ProjectionRuntimeStatus:
    """Pure current projection-runtime facts for one open :class:`Engine`.

    This is not a configuration echo and does not mutate the registry, storage,
    enrollment, queue, or scheduler. ``vector_unsupported_kinds`` is empty
    unless a declaration has an effective ``searchable→vector`` arm.
    """

    runtime_embedder_available: bool
    runtime_unavailability_reason: ProjectionRuntimeUnavailabilityReason
    projections: tuple[ProjectionRuntimeStatusEntry, ...]
    vector_unsupported_kinds: tuple[str, ...]
    vector_coverage: StoredHeadCoverageV1


@dataclass(frozen=True)
class EmbeddingReadiness:
    """Pure current embedding configuration and outstanding-work state."""

    state: EmbeddingReadinessState
    usable_embedder: bool
    pending_count: int
    affected_kinds: tuple[str, ...]
    code: Literal["FDB_EMBEDDER_REQUIRED"] | None
    operation: EmbeddingOperation | None
    remediations: tuple[str, ...]
    documentation_url: str | None


#: Edge endpoint validation policy for :class:`WriteOptions` and
#: :meth:`fathomdb.Engine.write_with_options`.
EndpointValidationMode = Literal["strict", "bulk_non_strict"]


@dataclass(frozen=True)
class WriteOptions:
    """Options controlling :meth:`fathomdb.Engine.write_with_options`.

    Defaults to ``endpoint_validation="strict"``. Opt into ``"bulk_non_strict"``
    to admit out-of-order same-scope edges with truthful
    :attr:`WriteReceipt.dangling_edge_endpoints` counts while keeping
    cross-scope endpoint refusal (``ScopeViolationError``) and all other batch
    invariants strict.
    """

    endpoint_validation: EndpointValidationMode = "strict"


@dataclass(frozen=True)
class BackupReport:
    """Result of :meth:`fathomdb.Engine.backup`."""

    path: str
    sha256: str
    bytes: int
    schema_version: int


@dataclass(frozen=True)
class CompactReport:
    """Result of :meth:`fathomdb.Engine.compact`."""

    auto_vacuum_mode: str
    page_count_before: int
    page_count_after: int
    freelist_before: int
    freelist_after: int
    pages_reclaimed: int
    wal_busy: int
    wal_log: int
    wal_checkpointed: int


@dataclass(frozen=True)
class WriteReceipt:
    """Receipt returned by ``engine.write``, ``engine.write_with_options``, and ``admin.configure``."""

    cursor: int
    #: G0 (Slice 15) — per-row ``write_cursor``s, 1:1 with the input batch
    #: order. The ``write_cursor``-as-row-id identity carrier; for an N-row
    #: batch this is ``[cursor - N + 1, …, cursor]``.
    row_cursors: tuple[int, ...] = ()
    #: Count of unresolved edge endpoints across surviving active edges
    #: (``superseded_at IS NULL``) written by this batch.
    #:
    #: Under ``"strict"`` endpoint validation (the default for ``engine.write``
    #: and ``engine.write_with_options``), any missing, inactive, superseded, or
    #: cross-scope endpoint rolls the batch back atomically with
    #: ``WriteValidationError``, so committed receipts always report ``0``.
    #: Under opt-in ``"bulk_non_strict"`` via ``engine.write_with_options``,
    #: ``from`` and ``to`` are probed independently against active same-scope
    #: canonical nodes (``superseded_at IS NULL AND state = 'active'``), so each
    #: surviving active edge contributes ``0``, ``1``, or ``2`` (and node-only /
    #: non-edge batches report ``0``).
    dangling_edge_endpoints: int = 0


@dataclass(frozen=True)
class SoftFallback:
    """Hybrid-search soft-fallback signal.

    `branch` indicates which non-essential branch could not contribute. Total
    request failure is not expressed via this carrier (see
    `dev/design/retrieval.md`).
    """

    branch: SoftFallbackBranch


@dataclass(frozen=True)
class SnippetOptions:
    """EP-17 match-centred snippet options (``search(..., snippet=...)``).

    ``max_bytes`` is the output budget in UTF-8 bytes, ellipses included
    (``40..=4000``); ``max_windows`` is ``1..=3``; ``head_bytes`` reserves the
    record start as its own window (``0..=max_bytes // 2``); ``highlights``
    asks for highlight ranges; ``max_point_queries`` caps the hits per search
    that get a combined span query, in rank order (``0..=255``; later hits get
    the record start; the per-term pass draws on a second pool of the same
    size).
    Search raises ``InvalidArgumentError`` for a value out of range;
    :func:`fathomdb.snippet_for` clamps instead.
    """

    max_bytes: int = 300
    max_windows: int = 1
    head_bytes: int = 0
    highlights: bool = False
    max_point_queries: int = 20

    def __post_init__(self) -> None:
        for name in ("max_bytes", "max_windows", "head_bytes", "max_point_queries"):
            value = getattr(self, name)
            # bool is an int subclass; reject it like the other SDK guards.
            if not isinstance(value, int) or isinstance(value, bool):
                raise TypeError(f"{name} must be an int, got {type(value).__name__!r}")
        if not isinstance(self.highlights, bool):
            raise TypeError(f"highlights must be a bool, got {type(self.highlights).__name__!r}")


@dataclass(frozen=True)
class SnippetV1:
    """One hit's snippet. Offsets are UTF-8 byte offsets ``(start, end)``.

    ``text`` is at most ``max_bytes`` bytes: the ``windows`` (body ranges)
    joined in body order with ``"… "``, ``" … "`` and ``" …"`` ellipses.
    ``spans`` are the body-relative match spans used; ``highlights`` are
    ranges into ``text`` and are empty unless requested; ``cut`` is true when
    any of the body is left out.

    Offsets index the UTF-8 encoding, not the ``str``. Slice the bytes and
    decode: ``body.encode("utf-8")[start:end].decode("utf-8")`` for a window
    or span, ``snippet.text.encode("utf-8")[start:end].decode("utf-8")`` for a
    highlight.
    """

    text: str
    anchor: SnippetAnchor
    windows: list[tuple[int, int]] = field(default_factory=list)
    spans: list[tuple[int, int]] = field(default_factory=list)
    highlights: list[tuple[int, int]] = field(default_factory=list)
    cut: bool = False
    scored_bytes: int | None = None


@dataclass(frozen=True)
class ArmDegradation:
    """One search arm that was requested but did not run, and why.

    ``"embedder_absent"`` means no numerical runtime was configured for this query.
    ``"embedder_timeout"`` means this query started in its provider but exceeded
    the dispatcher deadline; its worker retains its slot until it returns.
    ``"embedder_overloaded"`` means the query embedding was refused because
    the embed queue was full, or it expired in that queue. The search still
    returned the hits of its other arms.
    """

    arm: SoftFallbackBranch
    reason: DegradationReason


@dataclass(frozen=True)
class IdSpace:
    """C-2 (0.8.19 / OPP-12 Phase-1, TC-8) — the typed id-space carrier for
    `SearchHit.id`.

    `space` is the lowercase discriminant (`"logical"` | `"content"` |
    `"passage"`), mirroring the engine's `IdSpaceKind` enum (the C-2 binding —
    a typed carrier, not a magic-prefixed string). `value` is the bare id
    (id-space prefix stripped). The prefixed form is `f"{prefix}{value}"` where
    the prefix is `l:`/`h:`/`p:` — byte-identical to the pre-0.8.19 `stable_id`.
    Only `logical` ids are lifecycle-addressable (the `transition`/`purge`
    verbs, Phase-2 surface).
    """

    space: str
    value: str


@dataclass(frozen=True)
class SearchHit:
    """One structured hit in a `SearchResult` (G1 / AC-057a-clean).

    `id` (C-2 / 0.8.19, TC-8) is the typed, non-null, id-space-total hit id
    (`IdSpace` with `space` + `value`). Governed hits are `logical` (`"l:"`),
    doc-seeded hits `content` (`"h:"`), synthetic passages `passage` (`"p:"`).
    Its `value` is the bare (prefix-stripped) id; the prefixed form
    (`{prefix}{value}`) equals the pre-0.8.19 `stable_id` (which this subsumes) so
    cross-session real-gold keying continues on `id`; it survives re-ingest and
    never participates in ranking. The pre-C-2 positional `write_cursor` id is
    engine-internal and no longer surfaced.

    `score` is the raw per-branch relevance (`vec_distance_l2` for the vector
    branch, `bm25()` for the text branch); the two are not comparable raw.
    `branch` tags which retrieval branch produced the hit.

    `source_id` (G0 Phase-2) carries source-document provenance — the identifier
    `erase_source` consumes. TC-31 (0.8.20): populated on EVERY hit path, not
    just the graph arm. Node hits (text/vector) carry the node's own
    `source_id`; edge hits (edge-FTS, vector edge-fact) carry the edge's own;
    graph-arm hits carry the traversed edge's (unchanged). `None` only when the
    stored row really has NULL provenance: written before 0.8.20, or a governed
    row spared by the step-21 backfill under the TC-11 pin.

    `ce_score` (0.8.5 / EXP-0) is the per-candidate cross-encoder score
    (`ce_norm = sigmoid(ce_logit)`), set only for hits inside the reranked pool;
    `None` otherwise (out-of-pool, the identity path, or no CE model loaded).
    """

    id: IdSpace
    kind: str
    body: str
    score: float
    branch: SoftFallbackBranch
    source_id: str | None = None
    ce_score: float | None = None
    properties: PropertyMap | None = None


@dataclass(frozen=True)
class ReadView:
    """0.8.20 Slice 10b (R-20-RV / R-20-NV) — the read view.

    Every field is a RELAXATION, and every default is the STRICT view, so
    ``ReadView()`` — and omitting ``view=`` entirely — reproduces the shipped
    read behaviour exactly. Flags compose independently: each drops exactly one
    predicate and no other.

    Accepted by ``read.get`` / ``read.get_many`` / ``read.list`` and
    ``graph.neighbors``. Mirrors the TypeScript ``ReadView`` (cross-binding
    parity; ``snake_case`` here, ``camelCase`` there).

    World-time only — there is deliberately no ``history_as_of``.
    """

    #: Relax ``superseded_at IS NULL`` — include historical versions.
    include_superseded: bool = False
    #: Relax ``state = 'active'`` — include non-active lifecycle states.
    include_inactive: bool = False
    #: Relax the validity window entirely (ignores ``valid_as_of``).
    include_out_of_window: bool = False
    #: Validity instant, INTEGER epoch SECONDS. ``None`` means now.
    valid_as_of: int | None = None


@dataclass(frozen=True)
class ReadContextV1:
    """Versioned validity and eligibility context for frozen search."""

    view: ReadView = field(default_factory=ReadView)
    eligibility: "SearchFilter" = field(default_factory=lambda: SearchFilter())
    schema_version: int = 1


@dataclass(frozen=True)
class FrozenReadContextV1:
    """Authenticated database-local read context returned by the Engine."""

    effective_valid_at: int
    context: ReadContextV1
    token: str
    schema_version: int = 1


@dataclass(frozen=True)
class GraphQuerySeedV1:
    """Query seed for one bounded graph expansion."""

    schema_version: int
    type: Literal["query"]
    text: str
    ranked_limit: int


@dataclass(frozen=True)
class GraphExplicitSeedV1:
    """Caller-ordered logical-id seeds for one graph expansion."""

    schema_version: int
    type: Literal["explicit"]
    logical_ids: tuple[IdSpace, ...]


GraphSeedV1 = Union[GraphQuerySeedV1, GraphExplicitSeedV1]


@dataclass(frozen=True)
class CurrentGraphReadContextV1:
    """Current read context for one graph expansion."""

    schema_version: int
    type: Literal["current"]
    context: ReadContextV1


@dataclass(frozen=True)
class FrozenGraphReadContextV1:
    """Authenticated frozen read context for one graph expansion."""

    schema_version: int
    type: Literal["frozen"]
    context: FrozenReadContextV1


GraphReadContextV1 = Union[CurrentGraphReadContextV1, FrozenGraphReadContextV1]


@dataclass(frozen=True)
class GraphExpandRequestV1:
    """Complete, closed graph-expansion request."""

    schema_version: int
    seed: GraphSeedV1
    direction: TraversalDirection
    edge_kinds: tuple[str, ...]
    target_kinds: tuple[str, ...]
    context: GraphReadContextV1
    max_depth: int
    result_limit: int
    max_work_units: str
    include_explanation: bool
    include_evidence: bool = False
    edge_predicates: tuple[PropertyPredicate, ...] = ()
    target_predicates: tuple[PropertyPredicate, ...] = ()
    as_of_write_cursor: str | None = None
    as_of_epoch_ms: int | None = None


@dataclass(frozen=True)
class ResolvedGraphSeedV1:
    """One resolved seed in stable seed order."""

    schema_version: int
    logical_id: str
    seed_ordinal: int
    query_score: float | None


@dataclass(frozen=True)
class GraphOriginV1:
    """Compact deterministic origin for one graph target."""

    schema_version: int
    seed_logical_id: str
    seed_ordinal: int
    predecessor_logical_id: str
    target_logical_id: str
    hop_count: int
    terminal_edge_kind: str
    terminal_direction: TraversalDirection
    terminal_edge_properties: PropertyMap | None = None


@dataclass(frozen=True)
class GraphTargetV1:
    """One graph-expansion target and its selected origin."""

    schema_version: int
    logical_id: str
    kind: str
    body: str
    write_cursor: str
    origin: GraphOriginV1
    properties: PropertyMap | None = None


@dataclass(frozen=True)
class GraphTargetExplanationV1:
    """Lifecycle and dependency explanation for one target."""

    schema_version: int
    target_index: int
    origin: GraphOriginV1
    lifecycle_state: StructuralLifecycleStateV1
    dependency_state: StructuralDependencyStateV1


@dataclass(frozen=True)
class GraphExpansionExplanationV1:
    """Compact optional explanation for a graph expansion."""

    schema_version: int
    correlation_id: str
    seed_source: GraphSeedSourceV1
    read_mode: GraphReadModeV1
    projection_generation_id: str | None
    projection_origin: GraphProjectionOriginV1
    projection_readiness: GraphProjectionReadinessV1
    degradation_codes: tuple[GraphExpansionDegradationCodeV1, ...]
    per_target: tuple[GraphTargetExplanationV1, ...]


@dataclass(frozen=True)
class GraphEvidenceSidecarEntryV1:
    """Exact identities and opaque references for one graph target position."""

    target_index: int
    target_artifact_revision_id: str
    target_evidence_ref: str
    terminal_edge_artifact_revision_id: str
    terminal_edge_evidence_ref: str
    schema_version: int = 1


@dataclass(frozen=True)
class GraphEvidenceSidecarV1:
    """Opt-in exact-evidence sidecar for graph expansion."""

    entries: tuple[GraphEvidenceSidecarEntryV1, ...]
    schema_version: int = 1


@dataclass(frozen=True)
class GraphExpandResultV1:
    """Complete all-or-nothing graph-expansion result."""

    schema_version: int
    seeds: tuple[ResolvedGraphSeedV1, ...]
    targets: tuple[GraphTargetV1, ...]
    complete: bool
    work_units: str
    degradation_codes: tuple[GraphExpansionDegradationCodeV1, ...]
    explanation: GraphExpansionExplanationV1 | None
    evidence: GraphEvidenceSidecarV1 | None = None


@dataclass(frozen=True)
class GraphEvidenceResolveRequestV1:
    """Resolve one opaque graph reference under equivalent frozen authority."""

    evidence_ref: str
    context: FrozenReadContextV1
    schema_version: int = 1


@dataclass(frozen=True)
class GraphEvidenceArtifactV1:
    """Closed node-or-edge graph artifact returned by exact resolution."""

    artifact_class: Literal["node", "edge"]
    logical_id: str | None
    kind: str
    body: str | None
    from_id: str | None = None
    to_id: str | None = None
    properties: PropertyMap | None = None


@dataclass(frozen=True)
class ResolvedGraphEvidenceV1:
    """Canonical intrinsic evidence for an exact graph artifact revision."""

    artifact_revision_id: str
    artifact: GraphEvidenceArtifactV1
    source_id: str
    source_version_id: str
    source_revision_id: str
    locator: SourceLocator
    canonical_source_body: str
    evidence_text: str
    canonical_source_hash: CanonicalHash
    effective_valid_at: int
    artifact_lifecycle: "EvidenceArtifactLifecycleV1"
    source_lifecycle_state: str
    dependency: SourceDependencyV1 | None
    schema_version: int = 1


@dataclass(frozen=True)
class DependencyTraceRequestV1:
    """One-page, one-hop dependency trace under a frozen read context."""

    root_revision_id: str
    direction: DependencyTraceDirectionV1
    context: FrozenReadContextV1
    max_relations: int = 100
    max_work_units: int = 101
    schema_version: int = 1

    def __post_init__(self) -> None:
        from fathomdb.errors import DependencyTraceError

        def reject(reason: str, path: str) -> None:
            raise DependencyTraceError(f"{reason} at {path}", reason=reason, field_path=path)

        if (
            not isinstance(self.schema_version, int)
            or isinstance(self.schema_version, bool)
            or self.schema_version != 1
        ):
            reject("unsupported_schema_version", "/schemaVersion")


@dataclass(frozen=True)
class TraceNodeLifecycleV1:
    schema_version: int
    artifact_class: Literal["node", "edge"]
    superseded: bool
    valid_at_effective: bool
    state: Literal["pending", "active", "deleted"] | None = None


@dataclass(frozen=True)
class DependencyTraceNodeV1:
    schema_version: int
    artifact_revision_id: str
    artifact_class: Literal["node", "edge"]
    role: Literal["canonical_source", "derived"]
    depth: int
    lifecycle: TraceNodeLifecycleV1


@dataclass(frozen=True)
class DependencyTraceEdgeV1:
    schema_version: int
    dependency_id: str
    source_revision_id: str
    derived_revision_id: str
    registered_dependency_generation: str


@dataclass(frozen=True)
class TraceReadBoundaryV1:
    schema_version: int
    effective_at_epoch_s: int
    observed_write_boundary: str
    dependency_generation: str
    projection_generation_id: str


@dataclass(frozen=True)
class DependencyTraceResultV1:
    schema_version: int
    root_revision_id: str
    direction: DependencyTraceDirectionV1
    nodes: tuple[DependencyTraceNodeV1, ...]
    dependency_edges: tuple[DependencyTraceEdgeV1, ...]
    checked_work_units: int
    complete: bool
    read_boundary: TraceReadBoundaryV1


EVIDENCE_RESOLVE_MANY_MAX = 50


@dataclass(frozen=True)
class EvidenceSearchRequestV1:
    """Opt-in frozen search that requests one evidence reference per hit."""

    query: str
    context: FrozenReadContextV1
    rerank_depth: int = 0
    use_graph_arm: bool = False
    alpha: float = 0.3
    pool_n: int = 0
    include_explanation: bool = False
    limit: int = 10
    schema_version: int = 1
    graph_seed: GraphSeedMode = "graph_fts"
    graph_seed_k: int = 10
    graph_edge_kinds: Sequence[str] | None = None
    graph_edge_predicates: Sequence[PropertyPredicate] | None = None
    hints: bool = False


@dataclass(frozen=True)
class EvidenceResolveRequestV1:
    """Resolve an opaque reference under an equivalent frozen context."""

    evidence_ref: str
    context: FrozenReadContextV1
    schema_version: int = 1


@dataclass(frozen=True)
class EvidenceResolveManyRequestV1:
    """Resolve a bounded batch (1..=50) of opaque references under one frozen context."""

    evidence_refs: list[str] | tuple[str, ...]
    context: FrozenReadContextV1
    schema_version: int = 1


@dataclass(frozen=True)
class EvidenceResolveManyItemV1:
    """Per-reference outcome returned by ``Engine.resolve_evidence_many``."""

    status: Literal["resolved", "refused"]
    resolved: ResolvedEvidenceV1 | None = None
    reason: str | None = None
    field_path: str | None = None


@dataclass(frozen=True)
class EvidenceSidecarEntryV1:
    """Position-preserving evidence reference for one search hit."""

    result_index: int
    artifact_revision_id: str
    evidence_ref: str
    schema_version: int = 1


@dataclass(frozen=True)
class EvidenceContributionV1:
    """Ranking contribution attached to resolved evidence."""

    vector_rank: int | None
    text_rank: int | None
    graph_rank: int | None
    fused_score: float
    ce_score: float | None
    blended_score: float
    importance: float | None
    confidence: float | None
    schema_version: int = 1


@dataclass(frozen=True)
class EvidenceGraphOriginV1:
    """Compact graph origin for a graph-arm result."""

    kind: str
    edge_artifact_revision_id: str | None = None
    hop_count: int | None = None
    seed_source: GraphArmSeedSource = "edge_fts"


@dataclass(frozen=True)
class EvidenceProjectionOriginV1:
    """Projection generation and retrieval arm that produced evidence."""

    artifact_class: str
    representative_arm: str
    projection_generation_id: str
    graph_origin: EvidenceGraphOriginV1 | None = None
    schema_version: int = 1


@dataclass(frozen=True)
class EvidenceArtifactLifecycleV1:
    """Current authorized lifecycle facts for an evidence artifact."""

    kind: str
    state: str | None
    superseded: bool
    valid_at_effective: bool | None = None


@dataclass(frozen=True)
class EvidenceSearchResultV1:
    """Ordinary search result plus one evidence reference per hit."""

    search_result: "SearchResult"
    evidence: tuple[EvidenceSidecarEntryV1, ...]
    schema_version: int = 1


@dataclass(frozen=True)
class ResolvedEvidenceV1:
    """Exact canonical bytes and structural evidence metadata."""

    logical_id: str | None
    artifact_revision_id: str
    source_id: str
    source_version_id: str
    source_revision_id: str
    locator: SourceLocator
    canonical_source_body: str
    evidence_text: str
    canonical_source_hash: str
    effective_valid_at: int
    artifact_lifecycle: EvidenceArtifactLifecycleV1
    source_lifecycle_state: str
    projection_origin: EvidenceProjectionOriginV1
    retrieval_contribution: EvidenceContributionV1
    dependency: SourceDependencyV1 | None
    schema_version: int = 1
    properties: PropertyMap | None = None


class ProjectionRole:
    """0.8.20 Slice 15d (R-20-PR) — the three projection roles (set members).

    ``searchable→FTS`` and ``searchable→vector`` are NOT roles: they are tier
    labels carried by the ``fts`` / ``vector`` sub-objects of a
    :class:`ProjectionSpec`. Named ``roles``, not ``kind`` (``kind`` is the
    node/edge type discriminator). Mirrors the Rust ``ProjectionRole`` and the
    TypeScript ``ProjectionRole``.
    """

    FILTERABLE = "filterable"
    RANKABLE = "rankable"
    SEARCHABLE = "searchable"


@dataclass(frozen=True)
class ProjectionSpec:
    """0.8.20 Slice 15d (R-20-PR / C-1) — a declarative projection declaration.

    HITL-ratified shape ``{ name, roles: Set<ProjectionRole>, fts?, vector? }``.
    ``roles`` carries SET semantics (dedup + membership; an attribute can be
    filterable AND searchable). ``fts`` selects the ``searchable→FTS`` sub-target
    (with an optional custom tokenizer); ``vector`` selects ``searchable→vector``
    (with an optional embedder). The ``vector`` sub-object is STORED by Slice 15d;
    Slice 20 (R-20-DR) hangs the engine-set ``vector_dense_readiness`` off it.
    """

    name: str
    roles: frozenset[str]
    #: ``True`` when the ``searchable→FTS`` sub-target is declared.
    fts: bool = False
    #: Optional custom tokenizer; ``None`` = engine default (only with ``fts``).
    fts_tokenizer: str | None = None
    #: ``True`` when the ``searchable→vector`` sub-target is declared.
    vector: bool = False
    #: Optional embedder override; ``None`` = engine default (only with ``vector``).
    # New declarations accept only None; historical strings remain readable.
    vector_embedder: str | None = None
    #: 0.8.22 Slice 21 (F5) — **READ METADATA, engine-set.** ``"unavailable"``,
    #: ``"embedding"``, or ``"ready"`` when returned by
    #: :func:`fathomdb.read.projections` for a spec with ``vector=True``;
    #: ``None`` on every caller-authored spec.
    #:
    #: ``filterable`` / ``searchable→FTS`` are same-transaction (non-stale on
    #: commit) so they carry no readiness; ``searchable→vector`` is async and
    #: rebuild-durable, so it does. With no configured runtime it is
    #: ``"unavailable"``. Otherwise the value is
    #: DERIVED from outstanding projection work, never stored — which is what makes
    #: ``{vector-insert ∧ readiness := ready}`` atomic by construction: a
    #: ``"ready"`` reading can never be observed with the vector row absent.
    #:
    #: ``"pending"`` is NOT a value here: that token is reserved for the
    #: orthogonal ADMISSION axis (quarantine/trust, an app judgment).
    #:
    #: Supplying it to ``Engine.configure_projections`` is INERT — it is not part
    #: of the declaration and the engine always reports the derived truth — so
    #: ``read.projections`` output still re-applies as a no-op. Supplying it with
    #: ``vector=False``, or any spelling outside :data:`DenseReadiness`, is a hard
    #: :class:`fathomdb.errors.InvalidArgumentError` (it could not
    #: round-trip) — the EXISTING typed error, no new class minted.
    vector_dense_readiness: DenseReadiness | None = None
    #: Ordered literal object-member path in the canonical body. ``None`` keeps
    #: the legacy direct top-level lookup by ``name``.
    source: tuple[str, ...] | None = None
    #: Entity class targeted by this projection (``"node"`` or ``"edge"``).
    entity_class: PropertyEntityClass = "node"
    #: Explicit opt-in custom node kinds enrolled for vector indexing (only with ``vector=True``).
    vector_kinds: list[str] | None = None


@dataclass(frozen=True)
class ProjectionTarget:
    """Strictly typed projection identifier scoped by ``(entity_class, name)``."""

    name: str
    entity_class: PropertyEntityClass = "node"


@dataclass(frozen=True)
class ProjectionDelta:
    """0.8.20 Slice 15d (R-20-PR) — the diff ``configure_projections`` applied.

    Idempotent re-registration yields ``unchanged=True`` with all lists empty.
    A destructive change without an explicit drop raises
    ``ProjectionDestructiveError`` rather than returning a delta.
    """

    built: list[ProjectionTarget]
    dropped: list[ProjectionTarget]
    deferred: list[ProjectionTarget]
    unchanged: bool
    #: 0.8.20 Slice 22 (R-20-VC / TC-67) — node **kinds**, not attribute names:
    #: the vector-eligible kinds present in the corpus that the vector writer can
    #: NEVER commit, so no ``searchable→vector`` declaration will ever produce an
    #: embedding for them. Such rows remain fully FTS/lexically searchable.
    #:
    #: This is what distinguishes "``deferred`` because the embedder is still
    #: working / absent this session" (transient) from "this kind will never be
    #: embedded" (permanent). It is a STATE report, not a diff: it is populated on
    #: an idempotent re-apply too (``unchanged=True``), which is also how you
    #: refresh it after writing new kinds. Empty (never absent) when there is
    #: nothing to report. Output-only — ``configure_projections`` accepts specs,
    #: not deltas.
    vector_unsupported_kinds: list[str] = field(default_factory=list)


@dataclass(frozen=True)
class BoundaryCrossing:
    """0.8.20 Slice 10b (R-20-NV) — one node that crossed a validity boundary.

    A node whose window both opened AND closed inside the interrogated interval
    carries both fields, so they are independent optionals rather than an enum.
    """

    node: "NodeRecord"
    #: Set when the node BECAME VALID inside the interval.
    became_valid_at: int | None = None
    #: Set when the node BECAME INVALID inside the interval.
    became_invalid_at: int | None = None


@dataclass(frozen=True)
class NodeRecord:
    """Slice 30 (G2) — an ACTIVE canonical node returned by `read.get` /
    `read.get_many`.

    `logical_id` is the queried stable identity (echoed). `write_cursor` is the
    interim id carrier (the same column `SearchHit.id` carries). Only active rows
    (`superseded_at IS NULL`) are ever materialised into this shape. Mirrors the
    TypeScript `NodeRecord` (cross-binding parity).
    """

    logical_id: str
    kind: str
    body: str
    write_cursor: int
    properties: PropertyMap | None = None


@dataclass(frozen=True)
class OpStoreRow:
    """Slice 30 (G3) — one `operational_mutations` row returned by
    `read.collection` / `read.mutations`.

    `id` is the autoincrement PK and the after-id cursor key. `payload` is the
    stored `payload_json`. Mirrors the TypeScript `OpStoreRow` (cross-binding
    parity).
    """

    id: int
    collection: str
    record_key: str
    op_kind: str
    payload: str
    schema_id: str | None
    write_cursor: int


PageCursor = str


@dataclass(frozen=True)
class PageRequestV1:
    """Bounded version-1 request for a stable keyset page."""

    limit: int
    cursor: PageCursor | None = None
    schema_version: int = 1


@dataclass(frozen=True)
class PageV1(Generic[T]):
    """One stable keyset page under an authenticated frozen context."""

    items: list[T]
    next_cursor: PageCursor | None
    schema_version: int = 1


@dataclass(frozen=True)
class OperationalStateRecordV1:
    """Current value from a governed ``latest_state`` collection."""

    collection: str
    record_key: str
    payload: str
    schema_id: str | None
    write_cursor: int
    schema_version: int = 1


@dataclass(frozen=True)
class SearchFilter:
    """G10 — closed metadata filter for `engine.search(query, filter=...)`.

    All fields optional; an all-`None` filter (or no filter) is the unfiltered
    path. A **closed struct**, not an open filter DSL. `created_after` is a
    `created_at >= bound` lower bound in unix seconds. `status` filters the vec0
    `status` metadata column, which ships an empty-string sentinel only (no real
    population source yet — vec0 TEXT metadata is not NULL-able), so a
    `status="open"`-style filter prunes every row until a population slice lands.
    Mirrors the TypeScript `SearchFilter` (cross-binding parity).
    """

    source_type: str | None = None
    kind: str | None = None
    created_after: int | None = None
    status: str | None = None
    #: Ordered ``(projection_name, canonical_text)`` equality predicates.
    attributes: tuple[tuple[str, str], ...] = ()
    #: Typed property predicates over declared ``filterable`` node properties.
    property_predicates: list[PropertyPredicate] = field(default_factory=list)


@dataclass(frozen=True)
class QueryTrace:
    """0.8.8 EXP-OBS — query-level retrieval trace (mirror of engine `QueryTrace`).

    Present only on the opt-in ``search(..., explain=True)`` path, inside
    ``Explanation.trace``. ``query_chars`` is the query LENGTH only (never the
    text). ``embedder_id`` is ``"name@rev (dim=N)"`` (``""`` when none).
    Field-order/names mirror the TypeScript ``QueryTrace`` (cross-binding parity).
    """

    query_chars: int
    k: int
    rerank_depth: int
    pool_n: int
    alpha: float
    use_graph_arm: bool
    recency: bool
    embedder_id: str
    ce_active: bool
    vector_hits: int
    text_hits: int
    graph_hits: int
    #: Edge-FTS candidates excluded only by a node-scoped attribute predicate.
    #: Present on the opt-in ``explain=True`` sidecar so the exclusion is visible.
    dropped_edge_hits: int
    #: SHA-256 (lowercase hex) of the engine's effective query stop words,
    #: sorted and joined by newline; ``DEFAULT_STOP_WORDS_SHA256`` for the
    #: built-in list.
    stop_words_sha256: str = ""


@dataclass(frozen=True)
class PerHitExplain:
    """0.8.8 EXP-OBS — per-hit provenance + score breakdown (mirror of engine
    `PerHitExplain`); parallel to (and same order as) ``SearchResult.results``.

    ``id`` is the engine-internal positional ``write_cursor`` (an ``int``) — NOT
    the typed ``SearchHit.id`` (``IdSpace``). Correlate an explain entry to its
    ``SearchHit`` by ARRAY POSITION (``per_hit[i]`` ↔ ``results[i]``), not by id.
    ``arm`` is the winning arm
    (``== SearchHit.branch``). ``fused_score`` is the RAW post-recency, pre-CE RRF
    score (not normalized). ``ce_score`` (``== SearchHit.ce_score``) is the in-pool
    sigmoid ∈ [0,1] or ``None``. ``blended`` ``== SearchHit.score``.
    """

    id: int
    arm: SoftFallbackBranch
    vector_rank: int | None
    text_rank: int | None
    graph_rank: int | None
    fused_score: float
    ce_score: float | None
    blended: float
    #: 0.8.16 Slice 5 / F9 — node importance / edge confidence applied to this
    #: hit's contribution (``None`` = graceful-absent / neutral). Mirror the
    #: native ``PerHitExplain`` additive fields + the TypeScript ``PerHitExplain``
    #: (cross-binding parity). Appended with defaults (the Python evolution rule).
    importance: float | None = None
    confidence: float | None = None
    structural: StructuralInclusionV1 | None = None
    graph_seed_source: GraphArmSeedSource | None = None
    graph_hop_depth: int | None = None
    #: Pre-RRF cosine similarity (``1.0 - vec_distance_cosine``, clamped to
    #: ``[-1.0, 1.0]``) when this hit was scored by the vector arm
    #: (``vector_rank is not None``); ``None`` otherwise or for zero-norm vectors.
    vector_cosine: float | None = None


@dataclass(frozen=True)
class StructuralInclusionV1:
    """Content-free structural classification of one explained hit."""

    schema_version: int
    inclusion_state: StructuralInclusionStateV1
    projection_origin: StructuralProjectionOriginV1
    dependency_state: StructuralDependencyStateV1
    lifecycle_state: StructuralLifecycleStateV1
    degradation_codes: tuple[StructuralDegradationCodeV1, ...] = ()


@dataclass(frozen=True)
class Explanation:
    """0.8.8 EXP-OBS — opt-in retrieval explanation sidecar (mirror of engine
    `Explanation`): a query-level ``trace`` + a per-hit breakdown.

    Returned when ordinary or frozen retrieval explicitly requests explanation;
    ``None`` (default) keeps the result byte-identical to the pre-0.8.8 shape.
    """

    trace: QueryTrace
    per_hit: list[PerHitExplain] = field(default_factory=list)
    correlation_id: str = ""


@dataclass(frozen=True)
class Hint:
    """One opt-in agent search hint returned on ``SearchResult.hints``."""

    action: str
    reason: str
    mode: str | None = None
    limit: int | None = None
    arm: str | None = None
    cause: str | None = None


@dataclass(frozen=True)
class SearchResult:
    """Result returned by ordinary, frozen, or evidence-bearing search."""

    projection_cursor: int
    soft_fallback: SoftFallback | None = None
    results: list[SearchHit] = field(default_factory=list)
    #: 0.8.8 EXP-OBS (Slice 10) — opt-in explanation sidecar; ``None`` unless
    #: retrieval explicitly requests explanation. New optional field with a
    #: default (the Python evolution rule), so the non-explain shape is unchanged.
    explanation: Explanation | None = None
    #: Requested arms that did not run; ``None`` when no bounded cause is reported.
    degradations: list[ArmDegradation] | None = None
    #: EP-17 snippet sidecar: one ``SnippetV1`` per hit, in ``results`` order,
    #: when the search passed ``snippet=``; ``None`` otherwise.
    snippets: list[SnippetV1] | None = None
    #: Opt-in agent search hints sidecar when ``hints=True``; ``None`` otherwise.
    hints: list[Hint] | None = None


@dataclass(frozen=True)
class MigrationStepReport:
    """One row in `OpenReport.migration_steps`.

    Mirrors the native `fathomdb_schema::MigrationStepReport` per
    `src/rust/crates/fathomdb-engine/src/lib.rs:541-548`.
    """

    step_id: int
    duration_ms: int | None
    failed: bool


class DefaultEmbedderDownloadEvent(TypedDict):
    """`embedder_events` entry emitted when the loader downloads a weight
    file from HuggingFace. Per `dev/design/0.7.1-EU-6-FIX-2-design.md`
    §2.1. Mirrors the Rust emitter at
    `embedder_event_to_py` in `src/rust/crates/fathomdb-py/src/types.rs`."""

    kind: Literal["DefaultEmbedderDownload"]
    file: str
    url: str
    bytes: int
    sha256: str
    cache_path: str
    duration_ms: int


class DefaultEmbedderCacheHitEvent(TypedDict):
    """`embedder_events` entry emitted on a cache hit for a weight file.
    Per `dev/design/0.7.1-EU-6-FIX-2-design.md` §2.1."""

    kind: Literal["DefaultEmbedderCacheHit"]
    file: str
    sha256: str
    cache_path: str


class MeanVecPinnedEvent(TypedDict):
    """`embedder_events` entry emitted after the 256-doc threshold pins
    the workspace mean vector. Per
    `dev/design/0.7.1-EU-6-FIX-2-design.md` §2.1."""

    kind: Literal["MeanVecPinned"]
    dim: int
    doc_count: int


class UnknownEmbedderEvent(TypedDict):
    """Forward-compat fallback. Any `kind` not recognised by this build
    surfaces at runtime under this shape. Part of the public
    `EmbedderEvent` union for soundness (a future or replaced native
    extension may emit kinds this build does not know about). Because
    its `kind` field is the open type ``str``, pyright cannot exclude
    this member purely from a literal ``event["kind"] == "..."`` check
    — wrap such checks in :func:`is_known_embedder_event` first to
    recover precise narrowing on the three known variants.

    ``kind`` is **required** (the TypedDict is total): every event the
    native extension emits carries a ``kind`` discriminant, so accessing
    ``event["kind"]`` on the bare union is sound. Without totality pyright
    flags the access under ``reportTypedDictNotRequiredAccess``."""

    kind: str


EmbedderEvent = Union[
    DefaultEmbedderDownloadEvent,
    DefaultEmbedderCacheHitEvent,
    MeanVecPinnedEvent,
    UnknownEmbedderEvent,
]
"""Discriminated union surfaced by `OpenReport.embedder_events`. Includes
`UnknownEmbedderEvent` for forward-compat soundness. For precise literal
narrowing on the three known variants, gate the `if event["kind"] == "..."`
chain on :func:`is_known_embedder_event` first."""


def is_known_embedder_event(
    event: EmbedderEvent,
) -> TypeGuard[
    Union[
        DefaultEmbedderDownloadEvent,
        DefaultEmbedderCacheHitEvent,
        MeanVecPinnedEvent,
    ]
]:
    """Narrow an :data:`EmbedderEvent` to the three known variants.

    Used as a guard before discriminating on ``event["kind"]``. Pyright
    cannot exclude :class:`UnknownEmbedderEvent` (whose ``kind`` is the
    open type ``str``) from a literal ``kind == "..."`` check on the
    bare union — so the two-step pattern is::

        if is_known_embedder_event(event):
            if event["kind"] == "DefaultEmbedderDownload":
                bytes_: int = event["bytes"]  # narrowed precisely

    See ``dev/interfaces/python.md`` and
    ``dev/design/0.7.1-EU-6-FIX-2-design.md`` §6.3.
    """
    return event["kind"] in (
        "DefaultEmbedderDownload",
        "DefaultEmbedderCacheHit",
        "MeanVecPinned",
    )


@dataclass(frozen=True)
class EmbedderIdentity:
    """Embedder identity payload carried on `OpenReport.default_embedder`.

    Mirrors `fathomdb_embedder_api::EmbedderIdentity`.
    """

    name: str
    revision: str
    dimension: int


@dataclass(frozen=True)
class CudaAllocatorReport:
    """The CUDA allocator decision behind one device.

    Each string is the stable core name. `path` is `private`, `default_pool`
    or `synchronous`, and `None` when unknown. `pool_max_size_bytes` and
    `release_threshold` (`"0"` or `"max"`) are `None` unless the path is
    private. `pool_mode` is the pool mode in force (`"auto"`, `"on"`,
    `"off"`; `None` for a malformed `FATHOMDB_POOL_MODE`), and each
    `*_source` says whether a setting came from an open (`"sdk"`), its
    environment variable (`"env"`) or the default (`"default"`).
    """

    path: str | None
    reason: str
    pool_max_size_bytes: int | None
    release_threshold: str | None
    module_load_init: str
    pool_mode: str | None
    pool_mode_source: str | None
    pool_max_size_source: str | None
    pool_release_threshold_source: str | None


@dataclass(frozen=True)
class CudaLibraryReport:
    """One CUDA library the process loaded for a CUDA device.

    `library` is `driver`, `cublas`, `curand`, `cublasLt` or `nvrtc`;
    `path` is the canonical file (comparable with `/proc/self/maps`) and
    `built_major` the CUDA major the build checked it against.
    """

    library: str
    opened_as: str
    path: str | None
    version: str | None
    built_major: int


@dataclass(frozen=True)
class CudaDeviceInfo:
    """Safe CUDA provider facts associated with an effective CUDA selection.

    `cuda_allocator` is `None` off aarch64 Linux CUDA builds.
    `cuda_libraries` lists the CUDA libraries the probe checked and loaded.
    """

    ordinal: int
    uuid: str | None
    name: str | None
    driver_version: str | None
    compute_capability: str | None
    cuda_toolkit_version: str | None
    cuda_allocator: CudaAllocatorReport | None = None
    cuda_libraries: tuple[CudaLibraryReport, ...] = ()


@dataclass(frozen=True)
class CudaVisibleDevice:
    """One CUDA device visible to this process, indexed after `CUDA_VISIBLE_DEVICES`."""

    visible_ordinal: int
    uuid: str
    name: str
    compute_capability: str | None


@dataclass(frozen=True)
class EffectiveEmbedDevice:
    """The CPU or CUDA backend selected for one embedder device policy."""

    kind: Literal["cpu", "cuda"]
    cuda_device: CudaDeviceInfo | None


@dataclass(frozen=True)
class DeviceResolution:
    """Strict CPU/CUDA policy outcome captured when an embedder was constructed."""

    requested_policy: str
    cuda_compiled: bool
    effective_device: EffectiveEmbedDevice
    reason: str | None
    visible_cuda_devices: tuple[CudaVisibleDevice, ...] = ()
    selected_cuda_uuid: str | None = None


@dataclass(frozen=True)
class GpuGlobalFreeMeasurement:
    """Discrete global-free model proof with its raw control."""

    kind: Literal["global_free"]
    control_allocation_request_bytes: int
    control_block_count: int
    control_free_before_bytes: int
    control_free_after_bytes: int
    control_delta_bytes: int
    sole_gpu_consumer_precondition: str


@dataclass(frozen=True)
class GpuPrivatePoolUsedMeasurement:
    """Integrated private USED proof; context identity stays lossless text."""

    kind: Literal["private_pool_used"]
    context_id: str
    pool_identity: str
    used_before_bytes: int
    used_after_bytes: int
    delta_bytes: int
    control_request_bytes: int
    control_before_bytes: int
    control_live_bytes: int
    control_released_bytes: int
    pool_exclusivity_precondition: str


#: Exactly one current method-specific observation shape.
GpuAllocationMeasurement = GpuGlobalFreeMeasurement | GpuPrivatePoolUsedMeasurement


@dataclass(frozen=True)
class GpuAllocationWitness:
    """Current in-process v2 proof with exactly one typed measurement.

    Root global memory readings remain truthful diagnostics on private pools;
    only that variant's USED model/control accounting determines its proof.
    Byte counts are exact Python ints and context/pool identities stay strings.
    """

    schema: str
    process_id: int
    device_integrated: bool
    device_ordinal_requested: int
    device_ordinal_actual: int
    device_uuid: str
    device_name: str
    compute_capability: str
    free_before_bytes: int
    free_after_bytes: int
    total_bytes: int
    delta_bytes: int
    delta_floor_bytes: int
    embedded_vector_dim: int
    measurement: GpuAllocationMeasurement


@dataclass(frozen=True)
class OpenReport:
    """Structured open-time report owned by `dev/design/engine.md`.

    Captured at `Engine.open` time and surfaced via the engine-attached
    accessor `engine.open_report()` (Shape D, locked HITL 2026-05-24).
    The accessor is idempotent — the report is a snapshot, not live state.

    EU-5a1/5a2/5b added four embedder-related fields, surfaced by EU-6:

    - ``embedder_download_ms``: wall-time milliseconds the EU-3 loader
      spent fetching default-embedder weights, or ``None`` on full cache
      hit / caller-supplied embedder.
    - ``embedder_events``: list of structured loader event ``dict``s.
      Each carries a ``"kind"`` discriminant (``"DefaultEmbedderDownload"``,
      ``"DefaultEmbedderCacheHit"``, ``"MeanVecPinned"``) and a
      variant-specific payload in snake_case.
    - ``embedder_mean_centering_required``: static identity capability —
      ``True`` for the bge-small default identity, ``False`` otherwise.
    - ``embedder_mean_vec_pinned``: dynamic workspace state — ``True``
      iff ``_fathomdb_embedder_profiles.mean_vec IS NOT NULL`` after the
      256-doc threshold crossing.
    """

    schema_version_before: int
    schema_version_after: int
    migration_steps: list[MigrationStepReport]
    embedder_warmup_ms: int
    query_backend: str
    default_embedder: EmbedderIdentity
    embedder_download_ms: int | None = None
    embedder_events: list[EmbedderEvent] = field(default_factory=list)
    embedder_mean_centering_required: bool = False
    embedder_mean_vec_pinned: bool = False
    embedder_device_resolution: DeviceResolution | None = None
    reranker_device_resolution: DeviceResolution | None = None
    # 0.8.23 Slice 80.6 (D-80.6-6, AC80-6) — the in-process GPU allocation
    # witness measured during this open, or ``None`` when none was measured.
    # ``None`` means *no witness was taken*, never "a witness measured
    # nothing": a zero, negative, or below-floor allocation delta is a typed
    # failure inside the witness and fails the open, so a zero-valued record is
    # not reachable through this attribute.
    embedder_gpu_allocation_witness: GpuAllocationWitness | None = None
    #: SHA-256 (lowercase hex) of the engine's effective query stop words, so a
    #: receipt can record it without running a query.
    stop_words_sha256: str = ""
    #: True when this binary was compiled with the ``default-reranker`` feature.
    reranker_compiled: bool = False
    #: True when this binary was compiled with CUDA support (``embed-cuda`` or ``rerank-cuda``).
    cuda_compiled: bool = False
    #: True when local reranking is ready at open time without network I/O or GPU allocation.
    rerank_available: bool = False


@dataclass(frozen=True)
class ExpandedNode:
    """Slice 20 (G6) — one node reached by BFS traversal in `search_expand`.

    Carries the reachable `NodeRecord` and the hop distance from the nearest
    search-hit root.  Only nodes NOT already in the search-hit set appear here
    (deduplication: search-score takes priority).
    """

    node: NodeRecord
    hop_count: int


@dataclass(frozen=True)
class SearchExpandResult:
    """Slice 20 (G6) — result of `graph.search_expand`.

    `search_hits` — original RRF-scored results (same shape as `engine.search`).
    `expanded`    — nodes reachable from any search hit within `depth` hops
                    that are NOT in `search_hits`.
    `all_logical_ids` — deduplicated union of both sets (search hit `logical_id`s
                        resolved via `write_cursor` look-up + expanded `logical_id`s).
    """

    search_hits: list[SearchHit]
    expanded: list[ExpandedNode]
    all_logical_ids: list[str]
    #: Requested search arms that did not run; ``None`` when no bounded cause is reported.
    degradations: list[ArmDegradation] | None = None


@dataclass(frozen=True)
class VisibilityStateV1:
    """Content-free visibility snapshot of the database (`EP-01`)."""

    schema_version: int
    database_id: str
    generation: int
    nonce: str
    canonical_write_boundary: int
    projection_cursor: int


@dataclass(frozen=True)
class CounterSnapshot:
    """Snapshot of engine-internal counters returned by `engine.counters`.

    Field set mirrors the napi-rs `CounterSnapshot` in idiomatic snake_case
    per `dev/interfaces/python.md` § Engine-attached instrumentation and the
    cross-binding data-shape parity claim in `dev/design/bindings.md` § 1.
    """

    queries: int = 0
    writes: int = 0
    write_rows: int = 0
    admin_ops: int = 0
    cache_hit: int = 0
    cache_miss: int = 0


__all__ = [
    "CurrentGraphReadContextV1",
    "FrozenGraphReadContextV1",
    "GraphExpandRequestV1",
    "GraphExpandResultV1",
    "GraphEvidenceArtifactV1",
    "GraphEvidenceResolveRequestV1",
    "GraphEvidenceSidecarEntryV1",
    "GraphEvidenceSidecarV1",
    "GraphExpansionDegradationCodeV1",
    "GraphExpansionExplanationV1",
    "GraphExplicitSeedV1",
    "GraphOriginV1",
    "GraphProjectionOriginV1",
    "GraphProjectionReadinessV1",
    "GraphQuerySeedV1",
    "GraphReadContextV1",
    "GraphReadModeV1",
    "GraphSeedMode",
    "GraphArmSeedSource",
    "GraphSeedSourceV1",
    "GraphSeedV1",
    "GraphTargetExplanationV1",
    "GraphTargetV1",
    "ResolvedGraphSeedV1",
    "ResolvedGraphEvidenceV1",
    "TraversalDirection",
    "ReadView",
    "ReadContextV1",
    "FrozenReadContextV1",
    "BoundaryCrossing",
    "CounterSnapshot",
    "CudaAllocatorReport",
    "CudaDeviceInfo",
    "CudaLibraryReport",
    "CudaVisibleDevice",
    "DefaultEmbedderCacheHitEvent",
    "DefaultEmbedderDownloadEvent",
    "DeviceResolution",
    "EmbedderEvent",
    "EmbedderIdentity",
    "EffectiveEmbedDevice",
    "EndpointValidationMode",
    "EVIDENCE_RESOLVE_MANY_MAX",
    "EvidenceArtifactLifecycleV1",
    "EvidenceContributionV1",
    "EvidenceGraphOriginV1",
    "EvidenceProjectionOriginV1",
    "EvidenceResolveManyItemV1",
    "EvidenceResolveManyRequestV1",
    "EvidenceResolveRequestV1",
    "EvidenceSearchRequestV1",
    "EvidenceSearchResultV1",
    "EvidenceSidecarEntryV1",
    "ExpandedNode",
    "Explanation",
    "GpuAllocationWitness",
    "GpuAllocationMeasurement",
    "GpuGlobalFreeMeasurement",
    "GpuPrivatePoolUsedMeasurement",
    "Hint",
    "MeanVecPinnedEvent",
    "MigrationStepReport",
    "NodeRecord",
    "OpStoreRow",
    "OperationalCollectionInfo",
    "OperationalStateRecordV1",
    "PageCursor",
    "PageRequestV1",
    "PageV1",
    "OpenReport",
    "PerHitExplain",
    "ProjectionTarget",
    "PropertyComparisonOp",
    "PropertyEntityClass",
    "PropertyMap",
    "PropertyPredicate",
    "PropertyValue",
    "QueryTrace",
    "ResolvedEvidenceV1",
    "SearchExpandResult",
    "SearchFilter",
    "SearchHit",
    "SearchResult",
    "SoftFallback",
    "SoftFallbackBranch",
    "ArmDegradation",
    "DegradationReason",
    "SnippetAnchor",
    "SnippetOptions",
    "SnippetV1",
    "UnknownEmbedderEvent",
    "VisibilityStateV1",
    "BackupReport",
    "CompactReport",
    "WriteOptions",
    "WriteReceipt",
    "is_known_embedder_event",
]
