use super::*;
use crate::vector_storage::{DEFAULT_VECTOR_PARTITION, DEFAULT_VECTOR_PROFILE};

/// 0.8.20 Slice 15d (R-20-PR, C-1) — one member of a [`ProjectionSpec`]'s role
/// set. **Exactly three members** (HITL-ratified S8, `api-surface.md:87`):
/// `searchable→FTS` and `searchable→vector` are NOT roles — they are tier labels
/// carried by the `fts`/`vector` sub-objects of the spec, so an attribute is
/// `Searchable` once and the sub-objects select FTS-only / vector-only / both.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum ProjectionRole {
    /// Projects into the EAV store + its `(attr_name, attr_value)` composite
    /// index — cheap equality/range, built same-transaction.
    Filterable,
    /// The F9 importance/recency signal. **Graceful-absent (Q6a):** declaring
    /// it is legal and never errors, but the engine DEFERS the build until F9
    /// exists and grafts it on the next idempotent `configure_projections`.
    Rankable,
    /// Full-text / dense recall of the meaning text. The `fts`/`vector`
    /// sub-objects select the sub-target.
    Searchable,
}

impl ProjectionRole {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            ProjectionRole::Filterable => "filterable",
            ProjectionRole::Rankable => "rankable",
            ProjectionRole::Searchable => "searchable",
        }
    }

    #[must_use]
    pub fn from_str_opt(value: &str) -> Option<Self> {
        match value {
            "filterable" => Some(ProjectionRole::Filterable),
            "rankable" => Some(ProjectionRole::Rankable),
            "searchable" => Some(ProjectionRole::Searchable),
            _ => None,
        }
    }
}

/// 0.8.20 Slice 15d (R-20-PR) — the `searchable→FTS` sub-target selector.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ProjectionFts {
    /// Optional tokenizer override; `None` ⇒ the engine default FTS5 tokenizer
    /// (`body`-FTS's `porter unicode61 remove_diacritics 2`). A custom
    /// per-attr tokenizer is the ≥0.9.x multi-field FTS work — recorded but
    /// not honoured here (graceful-graft later, same as `rankable`).
    pub tokenizer: Option<String>,
}

/// 0.8.20 Slice 20 (R-20-DR) — the ENGINE-SET readiness of the
/// `searchable→vector` projection, per
/// `dev/design/record-lifecycle-protocol/projection-registry-and-async-embed.md`
/// §3.
///
/// **Exactly three members.** `filterable` and `searchable→FTS` are
/// same-transaction (non-stale on commit) so they need no readiness axis at all;
/// `searchable→vector` is **async, rebuild-durable**, so it carries one.
///
/// **Naming discipline (load-bearing).** The token **`pending` is RESERVED for
/// the admission axis** (quarantine/trust — an app judgment). Index-readiness is
/// a DIFFERENT, orthogonal dimension (a record can be
/// `active ∧ is_latest ∧ admissible` yet `dense_readiness = embedding`), so this
/// enum deliberately does **not** reuse that word: the non-ready member is
/// `Embedding`, never `Pending`.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum DenseReadiness {
    /// Engine-selected state for a session with no usable dense runtime (an
    /// absent embedder). Open-time verification refusal returns no Engine. Input remains
    /// accept-inert; reads select this through the shared runtime predicate.
    Unavailable,
    /// At least one row in the vector projection's row set has not yet reached a
    /// projection terminal — embedding is outstanding. This is the ONLY
    /// tolerable torn state: readiness `embedding` with the vector absent (the
    /// dense arm reads as partial and RRF under-ranks; it does not hide).
    Embedding,
    /// Every row in the vector projection's row set has reached a projection
    /// terminal — the dense arm is caught up. Because the vector INSERT and the
    /// terminal record are written in ONE transaction
    /// ([`commit_projection_outcomes`]), `Ready` can never be observed with the
    /// vector row absent (design §4.1 invariant 1).
    Ready,
}

impl DenseReadiness {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            DenseReadiness::Unavailable => "unavailable",
            DenseReadiness::Embedding => "embedding",
            DenseReadiness::Ready => "ready",
        }
    }

    /// The three accepted spellings. `"pending"` is DELIBERATELY not one of them
    /// (reserved for the admission axis) and so parses to `None`.
    #[must_use]
    pub fn from_str_opt(value: &str) -> Option<Self> {
        match value {
            "unavailable" => Some(DenseReadiness::Unavailable),
            "embedding" => Some(DenseReadiness::Embedding),
            "ready" => Some(DenseReadiness::Ready),
            _ => None,
        }
    }
}

/// 0.8.20 Slice 15d (R-20-PR) — the `searchable→vector` sub-target selector.
///
/// **Slice 20 (R-20-DR) attached `dense_readiness` HERE, additively:** this
/// sub-object is STORED by 15d (so the shape exists and a caller can declare a
/// vector projection); Slice 20 hangs the READ-METADATA readiness flag off it.
/// Nothing in 15d's persisted shape changed (the registry columns
/// `vector_embedder` + `vector_declared` still round-trip the declaration) —
/// **readiness is DERIVED, never stored**, so there is no schema step and no
/// separate flag that could tear (see [`derive_dense_readiness`]).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ProjectionVector {
    /// Historical read metadata; caller declarations must leave this `None`.
    /// Production engine providers are fixed to the built-in implementation before 1.x.
    pub embedder: Option<String>,
    /// 0.8.20 Slice 20 (R-20-DR) — **READ METADATA, engine-set.** Populated by
    /// [`Engine::read_projections`]; `None` on every caller-authored spec.
    ///
    /// It is **not part of the declaration**: `configure_projections` neither
    /// stores nor honours it (see [`StoredProjection::from_spec`], which reads
    /// only `embedder`), so a value supplied here is INERT — the engine always
    /// reports the derived truth. This is deliberately accept-inert rather than
    /// hard-reject so `read.projections` output stays feedable straight back
    /// into `configure_projections` (the fix-4 read→configure round-trip, which
    /// both bindings pin with a test).
    ///
    /// **0.8.20 Slice 23 (`R-20-SV`) correction (TC-39 class).** This doc used to
    /// justify accept-inert by analogy with "the already-audited accept-inert
    /// ruling on an `fts`/`vector` sub-object declared without the `searchable`
    /// role". **That ruling is OVERRULED** — the HITL ruled the shape an INVALID
    /// SPEC on 2026-07-24 and `apply_projection_config` now rejects it with
    /// [`EngineError::WriteValidation`]. `dense_readiness` accept-inert is
    /// UNCHANGED and stands on its own footing: it is engine-set READ METADATA,
    /// never part of the declaration, so there is nothing about it to reject.
    ///
    /// The bindings still HARD-REJECT the shapes that could
    /// not round-trip: a readiness supplied with `vector = false`, and any
    /// spelling outside `{unavailable, embedding, ready}`.
    pub dense_readiness: Option<DenseReadiness>,
    /// Optional explicit list of custom node kinds opted into dense vector indexing.
    pub kinds: Option<Vec<String>>,
}

/// 0.8.20 Slice 15d (R-20-PR / C-1) — a single declarative projection
/// declaration. HITL-ratified shape (`api-surface.md:85-89`):
/// `{ name, roles: Set<ProjectionRole>, fts?, vector? }`. `roles` carries SET
/// semantics (dedup + membership; an attribute can be `Filterable` AND
/// `Searchable`) — encoded here as a sorted, de-duplicated `BTreeSet`. Named
/// `roles`, not `kind` (`kind` is the node/edge type discriminator).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectionSpec {
    pub name: String,
    pub roles: BTreeSet<ProjectionRole>,
    pub fts: Option<ProjectionFts>,
    pub vector: Option<ProjectionVector>,
    /// Optional ordered literal object-member path in the canonical node body.
    /// `None` preserves the legacy direct top-level lookup by `name`.
    pub source: Option<Vec<String>>,
    /// Entity class targeted by this projection (`Node` by default, or `Edge` for
    /// `Filterable` edge properties).
    pub entity_class: PropertyEntityClass,
}

/// 0.8.20 Slice 15d (R-20-PR) — the diff [`Engine::configure_projections`]
/// applied. Idempotent re-registration yields `unchanged == true` with all
/// vecs empty (the "re-registration is a no-op" acceptance signal). A
/// destructive change without an explicit `drop` is an `Err`, not a delta.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ProjectionDelta {
    /// Projection targets whose same-transaction projections (EAV / property-FTS / CPV)
    /// were (re)built by this apply.
    pub built: Vec<ProjectionTarget>,
    /// Projection targets dropped (explicit `drop` list) — their projection
    /// rows and registry row removed.
    pub dropped: Vec<ProjectionTarget>,
    /// Projection targets whose declared roles were persisted but NOT built:
    /// `rankable` (F9 not yet live) and the `searchable→vector` sub-target
    /// (Slice 20). These graft on a future idempotent apply. No error.
    pub deferred: Vec<ProjectionTarget>,
    /// True iff nothing was built, dropped, or newly deferred — the whole apply
    /// diffed to a no-op.
    pub unchanged: bool,
    /// 0.8.20 Slice 22 (R-20-VC / **TC-67**) — **node KINDS, not attribute
    /// names.** The vector-eligible node kinds present in the corpus that the
    /// vector writer can NEVER commit, so no `searchable→vector` declaration
    /// will ever produce an embedding for them.
    ///
    /// # Why this field exists — the silence it replaces
    ///
    /// [`kind_is_vector_committable`] (Slice 20c fix-2) restricted enrolment to
    /// the kinds [`resolve_source_type`] maps, because enrolling any other kind
    /// is a permanent liveness wedge. That fix was correct and is unchanged —
    /// but it made the exclusion **silent**: the declaration persists, its name
    /// is pushed onto [`ProjectionDelta::deferred`], and the caller cannot tell
    /// "waiting on the embedder" (transient) from "this kind will never be
    /// embedded" (permanent). Per the HITL ruling on TC-67 the remedy is
    /// option **(c) REPORT** — the vocabulary is NOT grown and the Pack-1 D3
    /// partition-key lock is NOT touched (`dev/design/0.7.0-vector-quant-pack1.md`).
    ///
    /// # Axis, and why the name is what it is
    ///
    /// `built` / `dropped` / `deferred` are all lists of **projection attribute
    /// names**. This one is a list of **node kinds** — a different axis entirely,
    /// so the name says `kinds` explicitly and is prefixed `vector_` to bind it
    /// to the dense arm (an unsupported kind is still fully FTS/lexically
    /// searchable). Sorted and de-duplicated (`SELECT DISTINCT … ORDER BY kind`).
    ///
    /// # It is a STATE report, not a diff
    ///
    /// Unlike the other three vectors it does not describe what this call
    /// changed; it describes the corpus as it stands. So it is populated on an
    /// idempotent re-apply too (where `unchanged == true` and the other three
    /// are empty), and it deliberately does NOT feed [`ProjectionDelta::unchanged`].
    /// That is what makes the declare-time residual cheap to live with: to
    /// refresh the report after writing new kinds, re-apply the same spec — a
    /// no-op that still returns a current report.
    ///
    /// # Independent of the embedder
    ///
    /// Computed whenever a `searchable→vector` projection is declared, whether
    /// or not this session has a usable dense runtime. The vocabulary is static, so
    /// "this kind can never be embedded" is true in a no-embedder session too —
    /// and must not be conflated with the Q6a graceful-absent deferral, which is
    /// transient and is reported through `deferred`.
    ///
    /// Empty (never absent) when there is nothing to report.
    pub vector_unsupported_kinds: Vec<String>,
}

/// 0.8.20 Slice 5a (R-20-E1) — the class a row-owned projection table belongs
/// to, so the four maintenance sites can each truncate exactly the subset they
/// own without re-deriving a hand-rolled table list.
///
/// - `NodeFts` — same-txn lexical projection of a canonical NODE body.
/// - `EdgeFts` — same-txn lexical projection of a canonical EDGE body.
/// - `Vector` — the async vec0 materialization (written by the embed worker,
///   not by the write path — see [`project_canonical_node_row`]).
/// - `Readiness` — the terminal-cursor bookkeeping that lets
///   `advance_projection_cursor` walk past a row.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ProjectionClass {
    NodeFts,
    EdgeFts,
    Vector,
    Readiness,
    /// 0.8.20 Slice 15d (R-20-EAV) — the EAV attribute store (`filterable` +
    /// the value-at-rest for `searchable`). Same-transaction, row-owned.
    Attribute,
    /// 0.8.20 Slice 15d (R-20-EAV) — the property-FTS5 shadow of attribute
    /// values (`searchable→FTS`). Same-transaction, row-owned.
    PropertyFts,
    /// 0.8.31 Schema 38 — typed declared property index
    /// (`canonical_property_values`). Same-transaction, row-owned.
    PropertyValue,
}

/// 0.8.20 Slice 5a (R-20-E1) — one ROW-OWNED projection table: a shadow whose
/// rows are owned by a canonical row's `write_cursor` and therefore MUST die
/// with that row.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RowOwnedProjection {
    /// Table name. `'static` and never caller-derived: safe to interpolate.
    pub(crate) table: &'static str,
    /// The column carrying the owning canonical row's `write_cursor`. For the
    /// current head-only vec0 table this is `rowid`, equal to the write cursor.
    pub(crate) cursor_column: &'static str,
    class: ProjectionClass,
}

impl RowOwnedProjection {
    pub(crate) fn is_fts(&self) -> bool {
        matches!(
            self.class,
            ProjectionClass::NodeFts | ProjectionClass::EdgeFts | ProjectionClass::PropertyFts
        )
    }
}

/// 0.8.20 Slice 5a (R-20-E1) — **the** registry of row-owned projections.
///
/// Every table here is owned by a canonical `write_cursor` and is erased by
/// [`erase_row_projections`] whenever that canonical row is erased. Adding a
/// projection table WITHOUT registering it here re-opens the defect this slice
/// closes (`search_index_v2` was written by one site and deleted by one site,
/// out of five that maintain projections — so `excise_source` left the erased
/// body on disk in a content-storing FTS5 table). The `guard_row_owned_registry`
/// unit test introspects `sqlite_master` and fails if a `write_cursor`-keyed
/// table is missing from this list.
///
/// **NOT here, deliberately (design v5 §1.1): `_fathomdb_projection_state`.**
/// That table is KIND-owned — keyed by `kind`, holding a per-kind enqueue
/// watermark. Erasing one row must NOT rewind a whole kind's watermark, so it
/// must never be deleted per-cursor. A rebuild resets it deliberately; erasure
/// leaves it alone.
const fn manifest_str_eq(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    if ab.len() != bb.len() {
        return false;
    }
    let mut i = 0;
    while i < ab.len() {
        if ab[i] != bb[i] {
            return false;
        }
        i += 1;
    }
    true
}

const fn projection_class_for_table(table: &str) -> ProjectionClass {
    if manifest_str_eq(table, "search_index") || manifest_str_eq(table, "search_index_v2") {
        ProjectionClass::NodeFts
    } else if manifest_str_eq(table, "search_index_edges") {
        ProjectionClass::EdgeFts
    } else if manifest_str_eq(table, "vector_default")
        || manifest_str_eq(table, "_fathomdb_vector_spans")
        || manifest_str_eq(table, "_fathomdb_vector_rows")
    {
        ProjectionClass::Vector
    } else if manifest_str_eq(table, "_fathomdb_projection_terminal") {
        ProjectionClass::Readiness
    } else if manifest_str_eq(table, "canonical_attributes") {
        ProjectionClass::Attribute
    } else if manifest_str_eq(table, "property_search_index") {
        ProjectionClass::PropertyFts
    } else if manifest_str_eq(table, "canonical_property_values") {
        ProjectionClass::PropertyValue
    } else {
        panic!("row-owned TABLE_MANIFEST entry missing ProjectionClass mapping");
    }
}

const ROW_OWNED_PROJECTION_COUNT: usize = {
    let mut count = 0;
    let mut i = 0;
    while i < fathomdb_schema::TABLE_MANIFEST.len() {
        if fathomdb_schema::TABLE_MANIFEST[i].row_owned_cursor_column.is_some() {
            count += 1;
        }
        i += 1;
    }
    count
};

const ROW_OWNED_PROJECTIONS_STORAGE: [RowOwnedProjection; ROW_OWNED_PROJECTION_COUNT] = {
    const DUMMY: RowOwnedProjection =
        RowOwnedProjection { table: "", cursor_column: "", class: ProjectionClass::NodeFts };
    let mut out = [DUMMY; ROW_OWNED_PROJECTION_COUNT];
    let mut src = 0;
    let mut dst = 0;
    while src < fathomdb_schema::TABLE_MANIFEST.len() {
        let entry = &fathomdb_schema::TABLE_MANIFEST[src];
        if let Some(cursor_column) = entry.row_owned_cursor_column {
            out[dst] = RowOwnedProjection {
                table: entry.name,
                cursor_column,
                class: projection_class_for_table(entry.name),
            };
            dst += 1;
        }
        src += 1;
    }
    out
};

pub(crate) const ROW_OWNED_PROJECTIONS: &[RowOwnedProjection] = &ROW_OWNED_PROJECTIONS_STORAGE;

/// 0.8.20 Slice 5a (R-20-E1) — erase EVERY row-owned projection for one
/// canonical `write_cursor`. Returns the number of shadow rows deleted.
///
/// This is the single erasure primitive: `purge_inner` and `excise_source_inner`
/// both call it, so a new projection table becomes erasable by registering it in
/// [`ROW_OWNED_PROJECTIONS`] — not by remembering to patch two hand-rolled
/// delete lists (the omission that left erased bodies in `search_index_v2`).
pub(crate) enum EraseTargets {
    One(i64),
    Many(Vec<i64>),
}

impl From<i64> for EraseTargets {
    fn from(cursor: i64) -> Self {
        Self::One(cursor)
    }
}

impl<'a> From<&'a [i64]> for EraseTargets {
    fn from(cursors: &'a [i64]) -> Self {
        Self::Many(cursors.to_vec())
    }
}

pub(crate) fn erase_row_projections(
    tx: &Connection,
    targets: impl Into<EraseTargets>,
) -> rusqlite::Result<u64> {
    let targets = targets.into();
    let encoded = match &targets {
        EraseTargets::One(_) => None,
        EraseTargets::Many(cursors) => {
            Some(serde_json::to_string(cursors).map_err(|_| rusqlite::Error::InvalidQuery)?)
        }
    };
    let mut deleted = 0_u64;
    for projection in ROW_OWNED_PROJECTIONS {
        deleted = saturating_add_u64(
            deleted,
            delete_row_owned_projection(tx, projection, &targets, encoded.as_deref())?,
        );
    }
    Ok(deleted)
}

fn delete_row_owned_projection(
    tx: &Connection,
    projection: &RowOwnedProjection,
    targets: &EraseTargets,
    encoded: Option<&str>,
) -> rusqlite::Result<usize> {
    if projection.is_fts() {
        physical_erasure::mark_dirty(tx)?;
    }
    if projection.table == DEFAULT_VECTOR_PARTITION {
        let cursors = match targets {
            EraseTargets::One(cursor) => std::slice::from_ref(cursor),
            EraseTargets::Many(cursors) => cursors.as_slice(),
        };
        let mut deleted = 0_usize;
        for cursor in cursors {
            deleted =
                deleted.saturating_add(vector_storage::delete_vector_record_rows(tx, *cursor)?);
        }
        return Ok(deleted);
    }
    if projection.table == "canonical_property_values" {
        // `canonical_property_values` is `WITHOUT ROWID` with clustered PK
        // `(entity_class, write_cursor, attr_name)`. Constraining `entity_class`
        // keeps single- and multi-cursor deletes on `SEARCH USING PRIMARY KEY`.
        let (sql, parameter) = match targets {
            EraseTargets::One(cursor) => (
                "DELETE FROM canonical_property_values WHERE entity_class IN ('node', 'edge') AND write_cursor = ?1",
                rusqlite::types::Value::Integer(*cursor),
            ),
            EraseTargets::Many(_) => (
                "DELETE FROM canonical_property_values WHERE entity_class IN ('node', 'edge') AND write_cursor IN (SELECT value FROM json_each(?1))",
                rusqlite::types::Value::Text(
                    encoded.ok_or(rusqlite::Error::InvalidQuery)?.to_owned(),
                ),
            ),
        };
        return tx.execute(sql, [parameter]);
    }
    let (column, predicate, parameter) = match targets {
        EraseTargets::One(cursor) => {
            (projection.cursor_column, "= ?1".into(), rusqlite::types::Value::Integer(*cursor))
        }
        EraseTargets::Many(_) => {
            let predicate = if projection.is_fts() {
                // Scan UNINDEXED owner cursors once, then delete by native FTS rowid.
                format!(
                    "IN (SELECT rowid FROM {} WHERE {} IN (SELECT value FROM json_each(?1)))",
                    projection.table, projection.cursor_column
                )
            } else {
                "IN (SELECT value FROM json_each(?1))".into()
            };
            let column = if projection.is_fts() { "rowid" } else { projection.cursor_column };
            (
                column,
                predicate,
                rusqlite::types::Value::Text(
                    encoded.ok_or(rusqlite::Error::InvalidQuery)?.to_owned(),
                ),
            )
        }
    };
    let sql = format!("DELETE FROM {} WHERE {} {predicate}", projection.table, column);
    tx.execute(&sql, [parameter])
}

fn saturating_add_u64(acc: u64, n: usize) -> u64 {
    acc.saturating_add(n as u64)
}

/// 0.8.20 Slice 15d fix-1 finding 2 [P2] — purge the row-owned projections in
/// `classes` for ONE canonical `write_cursor`. Same registry-driven mechanism as
/// [`erase_row_projections`] (iterate [`ROW_OWNED_PROJECTIONS`], delete by the
/// declared cursor column) but scoped to a class SUBSET, so the write path can
/// drop a SUPERSEDED node's `Attribute` + `PropertyFts` rows — making the at-rest
/// property projection active-only — WITHOUT touching the `NodeFts`/`Vector`
/// shadows, whose stale rows the node read path already excludes by joining
/// `canonical_nodes WHERE superseded_at IS NULL`. Consistent with the erasure
/// model: an unregistered table is unreachable here, exactly as with erasure.
pub(crate) fn purge_row_projections_for_cursor_in(
    tx: &Connection,
    write_cursor: i64,
    classes: &[ProjectionClass],
) -> rusqlite::Result<u64> {
    let mut deleted: u64 = 0;
    for projection in ROW_OWNED_PROJECTIONS.iter().filter(|p| classes.contains(&p.class)) {
        deleted = saturating_add_u64(
            deleted,
            delete_row_owned_projection(tx, projection, &EraseTargets::One(write_cursor), None)?,
        );
    }
    Ok(deleted)
}

/// 0.8.20 Slice 5a (R-20-E1) — truncate the row-owned projections in `classes`.
/// Returns the number of shadow rows deleted.
pub(crate) fn truncate_row_projections_in(
    tx: &Connection,
    classes: &[ProjectionClass],
) -> rusqlite::Result<u64> {
    let mut deleted: u64 = 0;
    for projection in ROW_OWNED_PROJECTIONS.iter().filter(|p| classes.contains(&p.class)) {
        if projection.is_fts() {
            physical_erasure::mark_dirty(tx)?;
        }
        let sql = format!("DELETE FROM {}", projection.table);
        deleted = deleted.saturating_add(tx.execute(&sql, [])? as u64);
    }
    Ok(deleted)
}

/// 0.8.20 Slice 5a (R-20-E1) — truncate EVERY row-owned projection (the full
/// `rebuild_projections` invalidation). Kind-owned watermark state
/// (`_fathomdb_projection_state`) is deliberately untouched; the rebuild resets
/// readiness by rewinding the projection cursor instead.
#[cfg(feature = "operator")]
pub(crate) fn truncate_all_row_projections(tx: &Connection) -> rusqlite::Result<u64> {
    truncate_row_projections_in(
        tx,
        &[
            ProjectionClass::NodeFts,
            ProjectionClass::EdgeFts,
            ProjectionClass::Vector,
            ProjectionClass::Readiness,
            ProjectionClass::Attribute,
            ProjectionClass::PropertyFts,
            ProjectionClass::PropertyValue,
        ],
    )
}

/// 0.8.20 Slice 5a (R-20-E1) — which half of a projector's work a call site
/// wants. The projectors are TOTAL (they own every row-owned projection for a
/// canonical row); the pass selects the subset a replay site is rebuilding, so
/// no call site re-implements projection SQL inline.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ProjectionPass {
    /// The write path: same-txn FTS **and** async vector enqueue / readiness
    /// termination.
    Write,
    /// Lexical replay only (the open-path tokenizer reproject). Readiness and
    /// vector state are already correct and must not be perturbed.
    FtsOnly,
    /// Readiness + async-vector replay only (`rebuild_vec0`, i.e. a rebuild with
    /// `include_fts = false`): the FTS shadows are not being rebuilt in this
    /// pass, so they must not be written.
    ///
    /// Only the `operator` rebuild seam constructs this pass, so the DEFAULT
    /// (recovery-clean) build sees it as unconstructed — same gate rationale as
    /// the operator methods themselves (feature = gate, not delete).
    #[cfg_attr(not(feature = "operator"), allow(dead_code))]
    VectorOnly,
}

impl ProjectionPass {
    pub(crate) fn writes_fts(self) -> bool {
        matches!(self, ProjectionPass::Write | ProjectionPass::FtsOnly)
    }

    pub(crate) fn writes_vector_state(self) -> bool {
        matches!(self, ProjectionPass::Write | ProjectionPass::VectorOnly)
    }

    /// 0.8.20 Slice 15d (R-20-EAV) — whether this pass (re)projects the declared
    /// attribute set into the EAV store + property-FTS. Only the full `Write`
    /// pass does: the `FtsOnly` tokenizer-upgrade reproject predates step 24 (no
    /// registry/attribute tables exist at that migration point, so it must not
    /// touch them), and `VectorOnly` rebuilds only the async vector shadows. The
    /// operator FTS rebuild uses `Write`, so a full `rebuild_projections`
    /// re-derives attributes cleanly after `truncate_all_row_projections` clears
    /// the two attribute classes.
    pub(crate) fn writes_attributes(self) -> bool {
        matches!(self, ProjectionPass::Write)
    }
}

/// 0.8.20 Slice 15d (R-20-PR) — the on-disk registry row for one declared
/// projection, read back from `_fathomdb_projection_registry`.
///
/// **On-disk encoding of the optional sub-objects.** The `fts_tokenizer` column
/// is tri-valued: SQL `NULL` = no `fts` sub-object; empty string `""` = `fts`
/// present with the engine-default tokenizer; a non-empty string = `fts` with a
/// custom tokenizer. This is what lets `searchable→FTS with default tokenizer`
/// be distinguished durably from `searchable` with no FTS sub-target. `vector`
/// mirrors it with an explicit `vector_declared` bit plus a nullable
/// `vector_embedder`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct StoredProjection {
    pub(crate) roles: BTreeSet<ProjectionRole>,
    pub(crate) fts_present: bool,
    /// `Some(custom)` custom tokenizer; `None` = engine default (only
    /// meaningful when `fts_present`).
    pub(crate) fts_tokenizer: Option<String>,
    pub(crate) vector_declared: bool,
    pub(crate) vector_embedder: Option<String>,
    pub(crate) source: Option<Vec<String>>,
    pub(crate) entity_class: PropertyEntityClass,
    pub(crate) vector_kinds: Option<Vec<String>>,
}

impl StoredProjection {
    /// True iff the declared roles want the attribute VALUE stored at rest in
    /// the node EAV store (`canonical_attributes`).
    pub(crate) fn wants_eav(&self) -> bool {
        self.entity_class == PropertyEntityClass::Node
            && (self.roles.contains(&ProjectionRole::Filterable)
                || self.roles.contains(&ProjectionRole::Searchable))
    }

    /// True iff the declared roles project typed values into `canonical_property_values`.
    pub(crate) fn wants_property_value(&self) -> bool {
        self.roles.contains(&ProjectionRole::Filterable)
    }

    /// True iff a `searchable→FTS` property-FTS row should be written: the
    /// `searchable` role AND an `fts` sub-object.
    pub(crate) fn wants_property_fts(&self) -> bool {
        self.entity_class == PropertyEntityClass::Node
            && self.roles.contains(&ProjectionRole::Searchable)
            && self.fts_present
    }

    /// 0.8.20 Slice 21c (ledger `TC-71`) — **THE `searchable→vector` predicate.**
    /// True iff this declaration puts the attribute on the dense arm: the
    /// `searchable` role AND a `vector` sub-object. The exact analogue of
    /// [`StoredProjection::wants_property_fts`], for the same reason — the
    /// sub-object SELECTS a sub-target of `searchable`; it does not confer one.
    ///
    /// [`vector_projection_declared`] — the corpus-wide predicate gating all
    /// three enrolment paths (declare-time backfill, its drop inverse, and the
    /// write path's late enrolment) — routes through this so no call site can
    /// re-derive the rule and drift. Before it existed, that predicate keyed off
    /// `vector_declared` ALONE, so `{roles: [filterable], vector: {}}` — the
    /// combination Slice 15d documented as inert-but-round-trippable — enrolled
    /// node kinds, backfilled the corpus and made every later write enqueue an
    /// embedding in any session with a live embedder.
    ///
    /// **0.8.20 Slice 23 (`R-20-SV`):** that combination is no longer DECLARABLE
    /// — [`apply_projection_config`] rejects it as an invalid spec. This
    /// predicate still governs, because the shape survives at rest in every
    /// database that declared it while the engine accepted it, and it is read
    /// from the registry, not from a caller's spec.
    ///
    /// **Deliberately NOT the same as [`StoredProjection::has_deferred`]**, which
    /// keys off `vector_declared` alone and must keep doing so: that one feeds
    /// `ProjectionDelta.deferred`, a REPORTING field, and the round-trip contract
    /// wants a stored-but-unbuilt `vector` sub-object reported however it was
    /// declared. TC-71 changes what the engine DOES, not what it says.
    pub(crate) fn wants_vector(&self) -> bool {
        self.entity_class == PropertyEntityClass::Node
            && self.roles.contains(&ProjectionRole::Searchable)
            && self.vector_declared
    }

    /// The `fts_tokenizer` column value: `None` (SQL NULL) when no `fts`
    /// sub-object, else the custom tokenizer or `""` for engine-default.
    fn fts_column(&self) -> Option<String> {
        if self.fts_present {
            Some(self.fts_tokenizer.clone().unwrap_or_default())
        } else {
            None
        }
    }

    /// Build from the public [`ProjectionSpec`].
    pub(crate) fn from_spec(spec: &ProjectionSpec) -> Self {
        let vector_kinds = spec.vector.as_ref().and_then(|v| {
            v.kinds.as_ref().map(|kinds| {
                let unique: BTreeSet<String> = kinds.iter().cloned().collect();
                unique.into_iter().collect()
            })
        });
        StoredProjection {
            roles: spec.roles.clone(),
            fts_present: spec.fts.is_some(),
            fts_tokenizer: spec
                .fts
                .as_ref()
                .and_then(|f| f.tokenizer.clone())
                .filter(|t| !t.is_empty()),
            vector_declared: spec.vector.is_some(),
            vector_embedder: spec
                .vector
                .as_ref()
                .and_then(|v| v.embedder.clone())
                .filter(|e| !e.is_empty()),
            source: spec.source.clone(),
            entity_class: spec.entity_class,
            vector_kinds,
        }
    }

    /// Reconstruct the public [`ProjectionSpec`] for `read_projections`.
    pub(crate) fn to_spec(&self, name: &str) -> ProjectionSpec {
        ProjectionSpec {
            name: name.to_string(),
            roles: self.roles.clone(),
            fts: if self.fts_present {
                Some(ProjectionFts { tokenizer: self.fts_tokenizer.clone() })
            } else {
                None
            },
            vector: if self.vector_declared {
                Some(ProjectionVector {
                    embedder: self.vector_embedder.clone(),
                    dense_readiness: None,
                    kinds: self.vector_kinds.clone(),
                })
            } else {
                None
            },
            source: self.source.clone(),
            entity_class: self.entity_class,
        }
    }

    /// The set of ROLE spellings this declaration DEFERS rather than builds:
    /// `rankable` (F9 not live) and, since 15d builds no embedding, the
    /// `searchable→vector` sub-target. Used to populate `ProjectionDelta.deferred`.
    pub(crate) fn has_deferred(&self) -> bool {
        self.roles.contains(&ProjectionRole::Rankable) || self.vector_declared
    }
}

/// 0.8.20 Slice 15d (R-20-PR) — is `name` a well-formed attribute name?
///
/// Establishes the invariant "a name that `configure_projections` ACCEPTS must be
/// POPULATABLE": the write-path extraction compiles the SQLite JSON path
/// `$."<name>"` (double-quoted key). A name must therefore round-trip through
/// that quoted-key form unchanged. Rejects:
///   - empty;
///   - a double-quote `"` (would terminate the quoted key early → malformed path,
///     ERRORing inside the write transaction);
///   - a BACKSLASH `\` (fix-4 finding 1 [P2]): SQLite treats `\` as an escape
///     introducer inside the double-quoted JSON-path key, so a body key literally
///     containing `\` (e.g. `a\b`) is NOT matched by `$."a\b"`. Pre-fix the name
///     was accepted yet the attribute silently NEVER populated
///     `canonical_attributes` — an accept-then-never-populate footgun. Rejecting
///     it keeps the accept ⟹ works contract (mirrors the TC-33 hard-reject
///     philosophy);
///   - any ASCII control char (incl. NUL): not a safe/legible key spelling and
///     not reliably matchable through the quoted-key form.
///
/// Projection names are app-declared identifiers, so this charset restriction is
/// a legitimate contract. Caller-supplied, so it is validated at
/// `configure_projections` time (spec names AND the `drop` list).
/// Maximum UTF-8 byte length of a declared attribute / projection name so
/// authenticated resume cursors (`DataPlaneIntegrityCursorV1`) stay strictly
/// bounded under `CURSOR_MAX_BYTES`.
const MAX_ATTRIBUTE_NAME_BYTES: usize = 256;

fn is_valid_attribute_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_ATTRIBUTE_NAME_BYTES
        && !name.contains('"')
        && !name.contains('\\')
        && !name.chars().any(|c| c.is_control())
}

/// 0.8.20 Slice 15d — the SQLite JSON path that extracts attribute `name` from a
/// node body. `name` is pre-validated by [`is_valid_attribute_name`]; the path
/// is bound as a PARAMETER (never interpolated into SQL), so this is not an
/// injection surface even before that validation.
fn attribute_json_path(name: &str) -> String {
    format!("$.\"{name}\"")
}

/// SQLite JSON path for one declared projection. A declared source is an ordered
/// list of literal object-member names; it is never a caller-provided JSONPath.
/// Every segment is validated before persistence, and the resulting path is
/// always bound as a parameter rather than interpolated into SQL.
pub(crate) fn projection_json_path(name: &str, stored: &StoredProjection) -> String {
    match &stored.source {
        None => attribute_json_path(name),
        Some(segments) => {
            let mut path = String::from("$");
            for segment in segments {
                path.push_str(".\"");
                path.push_str(segment);
                path.push('"');
            }
            path
        }
    }
}

/// Refuse a source path that cannot be safely represented as SQLite quoted
/// member selectors. Empty paths would select the whole body rather than one
/// member and therefore do not meet the scalar-projection contract.
fn is_valid_projection_source(source: &[String]) -> bool {
    !source.is_empty() && source.iter().all(|segment| is_valid_attribute_name(segment))
}

/// Reject only nested-source object/array terminals. Legacy top-level
/// projections retain their shipped skip-composite behaviour for compatibility.
fn nested_projection_terminal_is_composite(
    conn: &Connection,
    body: &str,
    name: &str,
    stored: &StoredProjection,
) -> rusqlite::Result<bool> {
    if stored.source.is_none() {
        return Ok(false);
    }
    let path = projection_json_path(name, stored);
    let terminal: Option<String> = conn.query_row(
        "SELECT CASE WHEN json_valid(?1) THEN json_type(?1, ?2) END",
        params![body, path],
        |row| row.get(0),
    )?;
    Ok(matches!(terminal.as_deref(), Some("object") | Some("array")))
}

/// Validate nested source terminals across the active rows a declaration would
/// backfill. The caller owns the transaction, so `WriteValidation` aborts it
/// rather than leaving a partly reconfigured registry.
fn validate_projection_source_backfill(
    conn: &Connection,
    name: &str,
    stored: &StoredProjection,
) -> Result<(), EngineError> {
    if stored.entity_class != PropertyEntityClass::Node || stored.source.is_none() {
        return Ok(());
    }
    let mut stmt = conn
        .prepare(
            "SELECT body, properties FROM canonical_nodes
             WHERE superseded_at IS NULL AND state = 'active'",
        )
        .map_err(|_| EngineError::Storage)?;
    let rows = stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, crate::properties::decode_properties_row_col(row, 1)?))
        })
        .map_err(|_| EngineError::Storage)?;
    for row in rows {
        let (body, properties) = row.map_err(|_| EngineError::Storage)?;
        if properties.as_ref().is_some_and(|map| map.contains_key(name)) {
            continue;
        }
        if nested_projection_terminal_is_composite(conn, &body, name, stored)
            .map_err(|_| EngineError::Storage)?
        {
            return Err(EngineError::WriteValidation);
        }
    }
    Ok(())
}

pub(crate) type ProjectionRegistryMap = BTreeMap<(PropertyEntityClass, String), StoredProjection>;

/// Validate every nested source present in a normal node write before the write
/// transaction starts. This keeps an object/array terminal in the existing
/// `WriteValidation` family and guarantees the whole batch is rejected.
///
/// Returns the loaded projection registry when canonical writes are present so
/// the caller can reuse it inside `commit_batch` without reloading 3 registry
/// tables while the writer connection lock is continuously held.
pub(crate) fn validate_nested_projection_sources_for_write(
    conn: &Connection,
    batch: &[PreparedWrite],
) -> Result<Option<ProjectionRegistryMap>, EngineError> {
    let has_canonical = batch.iter().any(|write| {
        matches!(
            write,
            PreparedWrite::Node { .. }
                | PreparedWrite::Edge { .. }
                | PreparedWrite::ProvenancedNode(_)
                | PreparedWrite::ProvenancedEdge(_)
        )
    });
    if !has_canonical {
        return Ok(None);
    }
    let registry = load_projection_registry(conn).map_err(|_| EngineError::Storage)?;
    if registry
        .values()
        .all(|stored| stored.entity_class != PropertyEntityClass::Node || stored.source.is_none())
    {
        return Ok(Some(registry));
    }
    for write in batch {
        let write = storage_write_shape(write);
        let PreparedWrite::Node { body, properties, .. } = write.as_ref() else { continue };
        validate_nested_projection_sources_for_body_in_registry(
            conn,
            body,
            properties.as_ref(),
            &registry,
        )?;
    }
    Ok(Some(registry))
}

pub(crate) fn validate_nested_projection_sources_for_body(
    conn: &Connection,
    body: &str,
    properties: Option<&PropertyMap>,
) -> Result<(), EngineError> {
    let registry = load_projection_registry(conn).map_err(|_| EngineError::Storage)?;
    validate_nested_projection_sources_for_body_in_registry(conn, body, properties, &registry)
}

/// Validate one body against a registry snapshot owned by the caller. Batch
/// writes load this snapshot once, keeping validation proportional to bodies
/// plus declarations rather than repeating registry I/O for every row.
fn validate_nested_projection_sources_for_body_in_registry(
    conn: &Connection,
    body: &str,
    properties: Option<&PropertyMap>,
    registry: &BTreeMap<(PropertyEntityClass, String), StoredProjection>,
) -> Result<(), EngineError> {
    for ((entity_class, name), stored) in registry {
        if *entity_class != PropertyEntityClass::Node {
            continue;
        }
        if properties.is_some_and(|map| map.contains_key(name)) {
            continue;
        }
        if nested_projection_terminal_is_composite(conn, body, name, stored)
            .map_err(|_| EngineError::Storage)?
        {
            return Err(EngineError::WriteValidation);
        }
    }
    Ok(())
}

/// 0.8.20 Slice 15d (R-20-PR) — load the durable projection registry
/// (`_fathomdb_projection_registry`) into a name→[`StoredProjection`] map. This
/// is the derived-cache source (Q5) that boot re-derive and every
/// `configure_projections` diff read.
fn decode_stored_projection_row(
    row: &rusqlite::Row<'_>,
    col_offset: usize,
    has_step38_cols: bool,
) -> rusqlite::Result<StoredProjection> {
    let roles_json: String = row.get(col_offset)?;
    let fts_col: Option<String> = row.get(col_offset + 1)?;
    let vector_embedder: Option<String> = row.get(col_offset + 2)?;
    let vector_declared: i64 = row.get(col_offset + 3)?;
    let source_col_idx = col_offset + 4;
    let source_json: Option<String> = row.get(source_col_idx)?;
    let (entity_class_col, vector_kinds_json, vk_col_idx) = if has_step38_cols {
        (
            row.get::<_, String>(col_offset + 5)?,
            row.get::<_, Option<String>>(col_offset + 6)?,
            col_offset + 6,
        )
    } else {
        ("node".to_string(), None, source_col_idx)
    };
    let roles: BTreeSet<ProjectionRole> = parse_roles_json(&roles_json);
    let fts_present = fts_col.is_some();
    let fts_tokenizer = fts_col.filter(|t| !t.is_empty());
    let source = source_json
        .map(|encoded| serde_json::from_str::<Vec<String>>(&encoded))
        .transpose()
        .map_err(|err| {
            rusqlite::Error::FromSqlConversionFailure(
                source_col_idx,
                rusqlite::types::Type::Text,
                Box::new(err),
            )
        })?;
    let entity_class =
        PropertyEntityClass::parse(&entity_class_col).ok_or(rusqlite::Error::InvalidQuery)?;
    let vector_kinds = vector_kinds_json
        .map(|encoded| serde_json::from_str::<Vec<String>>(&encoded))
        .transpose()
        .map_err(|err| {
            rusqlite::Error::FromSqlConversionFailure(
                vk_col_idx,
                rusqlite::types::Type::Text,
                Box::new(err),
            )
        })?
        .map(|kinds| {
            let unique: BTreeSet<String> = kinds.into_iter().collect();
            unique.into_iter().collect::<Vec<String>>()
        });
    Ok(StoredProjection {
        roles,
        fts_present,
        fts_tokenizer,
        vector_declared: vector_declared != 0,
        vector_embedder,
        source,
        entity_class,
        vector_kinds,
    })
}

pub(crate) fn load_projection_registry(
    conn: &Connection,
) -> rusqlite::Result<BTreeMap<(PropertyEntityClass, String), StoredProjection>> {
    let mut out = BTreeMap::new();
    let table_exists: bool = conn
        .prepare_cached(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = '_fathomdb_projection_registry'",
        )?
        .query_row([], |_| Ok(true))
        .optional()?
        .unwrap_or(false);
    if !table_exists {
        return Ok(out);
    }
    let has_step38_cols = conn
        .prepare_cached(
            "SELECT entity_class, vector_kinds FROM _fathomdb_projection_registry LIMIT 0",
        )
        .is_ok();
    if has_step38_cols {
        let mut stmt = conn.prepare_cached(
            "SELECT name, roles, fts_tokenizer, vector_embedder, vector_declared, source, \
                    entity_class, vector_kinds
             FROM _fathomdb_projection_registry",
        )?;
        let rows = stmt.query_map([], |row| {
            let name: String = row.get(0)?;
            let stored = decode_stored_projection_row(row, 1, true)?;
            Ok((name, stored))
        })?;
        for row in rows {
            let (name, stored) = row?;
            out.insert((stored.entity_class, name), stored);
        }
    } else {
        let mut stmt = conn.prepare_cached(
            "SELECT name, roles, fts_tokenizer, vector_embedder, vector_declared, source
             FROM _fathomdb_projection_registry",
        )?;
        let rows = stmt.query_map([], |row| {
            let name: String = row.get(0)?;
            let stored = decode_stored_projection_row(row, 1, false)?;
            Ok((name, stored))
        })?;
        for row in rows {
            let (name, stored) = row?;
            out.insert((stored.entity_class, name), stored);
        }
    }
    Ok(out)
}

#[cfg(feature = "operator")]
pub(crate) fn load_projection_registry_row(
    conn: &Connection,
    entity_class: PropertyEntityClass,
    name: &str,
) -> rusqlite::Result<Option<StoredProjection>> {
    let has_step38_cols = conn
        .prepare_cached(
            "SELECT entity_class, vector_kinds FROM _fathomdb_projection_registry LIMIT 0",
        )
        .is_ok();
    if has_step38_cols {
        conn.query_row(
            "SELECT roles,fts_tokenizer,vector_embedder,vector_declared,source,entity_class,vector_kinds \
             FROM _fathomdb_projection_registry WHERE entity_class=?1 AND name=?2",
            params![entity_class.as_str(), name],
            |row| decode_stored_projection_row(row, 0, true),
        )
        .optional()
    } else if entity_class == PropertyEntityClass::Node {
        conn.query_row(
            "SELECT roles,fts_tokenizer,vector_embedder,vector_declared,source \
             FROM _fathomdb_projection_registry WHERE name=?1",
            [name],
            |row| decode_stored_projection_row(row, 0, false),
        )
        .optional()
    } else {
        Ok(None)
    }
}

/// Roles are persisted as a compact, sorted, comma-separated list (set
/// semantics; order-independent). Unknown tokens are ignored (forward-compat).
fn parse_roles_json(s: &str) -> BTreeSet<ProjectionRole> {
    s.split(',').filter_map(|t| ProjectionRole::from_str_opt(t.trim())).collect()
}

fn roles_to_storage(roles: &BTreeSet<ProjectionRole>) -> String {
    roles.iter().map(|r| r.as_str()).collect::<Vec<_>>().join(",")
}

/// 0.8.20 Slice 15d (R-20-PR) — write/overwrite one registry row.
fn persist_projection_row(
    tx: &Connection,
    name: &str,
    stored: &StoredProjection,
) -> rusqlite::Result<()> {
    let source = stored
        .source
        .as_ref()
        .map(serde_json::to_string)
        .transpose()
        .map_err(|err| rusqlite::Error::ToSqlConversionFailure(Box::new(err)))?;
    let vector_kinds = stored
        .vector_kinds
        .as_ref()
        .map(serde_json::to_string)
        .transpose()
        .map_err(|err| rusqlite::Error::ToSqlConversionFailure(Box::new(err)))?;
    tx.execute(
        "INSERT INTO _fathomdb_projection_registry
             (name, roles, fts_tokenizer, vector_embedder, vector_declared, source, entity_class, vector_kinds)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(entity_class, name) DO UPDATE SET
             roles = excluded.roles,
             fts_tokenizer = excluded.fts_tokenizer,
             vector_embedder = excluded.vector_embedder,
             vector_declared = excluded.vector_declared,
             source = excluded.source,
             vector_kinds = excluded.vector_kinds",
        params![
            name,
            roles_to_storage(&stored.roles),
            stored.fts_column(),
            stored.vector_embedder,
            i64::from(stored.vector_declared),
            source,
            stored.entity_class.as_str(),
            vector_kinds,
        ],
    )?;
    Ok(())
}

/// 0.8.20 Slice 15d (R-20-PR) — delete one registry row.
fn remove_projection_row(
    tx: &Connection,
    entity_class: PropertyEntityClass,
    name: &str,
) -> rusqlite::Result<()> {
    tx.execute(
        "DELETE FROM _fathomdb_projection_registry WHERE entity_class = ?1 AND name = ?2",
        params![entity_class.as_str(), name],
    )?;
    Ok(())
}

/// Backfill `canonical_property_values` for all already-registered Schema-37
/// node projections inside the Schema 37 -> 38 migration transaction.
///
/// `STEP_38_SQL` creates `canonical_property_values` empty. Populating it in
/// the same migration transaction keeps `canonical_property_values` immediately
/// consistent with `_fathomdb_projection_registry` (so read-only
/// `data-plane-integrity` passes immediately and first Schema-38 open does not
/// rederive projections / mark FTS sanitation dirty).
pub(crate) fn backfill_canonical_property_values_for_schema_38(
    tx: &Connection,
) -> rusqlite::Result<()> {
    let registry = load_projection_registry(tx)?;
    if registry.is_empty() {
        return Ok(());
    }
    let rows: Vec<(i64, String, Option<PropertyMap>)> = {
        let mut stmt = tx.prepare(
            "SELECT write_cursor, body, properties FROM canonical_nodes
             WHERE superseded_at IS NULL AND state = 'active'",
        )?;
        let collected = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    crate::properties::decode_properties_row_col(row, 2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        collected
    };
    for ((entity_class, name), stored) in &registry {
        if *entity_class != PropertyEntityClass::Node || !stored.wants_property_value() {
            continue;
        }
        for (cursor, body, properties) in &rows {
            if let Some(typed_value) =
                extract_typed_node_property(tx, body, properties.as_ref(), name, stored)?
            {
                insert_canonical_property_value(
                    tx,
                    PropertyEntityClass::Node,
                    *cursor,
                    name,
                    &typed_value,
                )?;
            }
        }
    }
    Ok(())
}

/// 0.8.20 Slice 15d (R-20-EAV) — delete every projection row for one
/// `(entity_class, name)` pair (node-only EAV + property-FTS untouched on edge drops).
fn clear_attribute_projection(
    tx: &Connection,
    entity_class: PropertyEntityClass,
    name: &str,
) -> rusqlite::Result<()> {
    if entity_class == PropertyEntityClass::Node {
        physical_erasure::mark_dirty(tx)?;
        tx.execute("DELETE FROM property_search_index WHERE attr_name = ?1", params![name])?;
        tx.execute("DELETE FROM canonical_attributes WHERE attr_name = ?1", params![name])?;
    }
    tx.execute(
        "DELETE FROM canonical_property_values WHERE entity_class = ?1 AND attr_name = ?2",
        params![entity_class.as_str(), name],
    )?;
    Ok(())
}

fn property_value_to_eav_cow(value: &PropertyValue) -> std::borrow::Cow<'_, str> {
    match value {
        PropertyValue::String(s) => std::borrow::Cow::Borrowed(s.as_str()),
        PropertyValue::Int(i) => std::borrow::Cow::Owned(i.to_string()),
        PropertyValue::Float(f) => {
            let norm = crate::properties::normalize_finite_f64(*f).unwrap_or(*f);
            std::borrow::Cow::Owned(
                serde_json::to_string(&norm).unwrap_or_else(|_| norm.to_string()),
            )
        }
        PropertyValue::Bool(b) => std::borrow::Cow::Borrowed(if *b { "true" } else { "false" }),
    }
}

fn property_value_to_eav_string(value: &PropertyValue) -> String {
    property_value_to_eav_cow(value).into_owned()
}

fn insert_canonical_property_value(
    tx: &Connection,
    entity_class: PropertyEntityClass,
    cursor: i64,
    name: &str,
    value: &PropertyValue,
) -> rusqlite::Result<()> {
    let (value_type, text_val, num_val, bool_val): (
        &str,
        Option<&str>,
        rusqlite::types::Value,
        Option<i64>,
    ) = match value {
        PropertyValue::String(s) => {
            ("string", Some(s.as_str()), rusqlite::types::Value::Null, None)
        }
        PropertyValue::Int(i) => ("integer", None, rusqlite::types::Value::Integer(*i), None),
        PropertyValue::Float(f) => {
            let norm =
                crate::properties::normalize_finite_f64(*f).ok_or(rusqlite::Error::InvalidQuery)?;
            ("float", None, rusqlite::types::Value::Real(norm), None)
        }
        PropertyValue::Bool(b) => {
            ("boolean", None, rusqlite::types::Value::Null, Some(i64::from(*b)))
        }
    };
    tx.prepare_cached(
        "INSERT OR REPLACE INTO canonical_property_values(
             entity_class, write_cursor, attr_name, value_type, text_val, num_val, bool_val
         ) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
    )?
    .execute(params![
        entity_class.as_str(),
        cursor,
        name,
        value_type,
        text_val,
        num_val,
        bool_val
    ])?;
    Ok(())
}

fn parse_body_json_object(body: &str) -> Option<serde_json::Value> {
    if !body.trim_start().starts_with('{') {
        return None;
    }
    match serde_json::from_str::<serde_json::Value>(body) {
        Ok(value @ serde_json::Value::Object(_)) => Some(value),
        _ => None,
    }
}

fn extract_typed_node_property_from_parsed_body(
    parsed_body: Option<&serde_json::Value>,
    name: &str,
    stored: &StoredProjection,
) -> Option<PropertyValue> {
    let root = parsed_body?;
    let terminal = match &stored.source {
        None => root.as_object()?.get(name)?,
        Some(segments) => {
            let mut current = root;
            for segment in segments {
                current = current.as_object()?.get(segment.as_str())?;
            }
            current
        }
    };
    match terminal {
        serde_json::Value::String(s) => Some(PropertyValue::String(s.clone())),
        serde_json::Value::Bool(b) => Some(PropertyValue::Bool(*b)),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Some(PropertyValue::Int(i))
            } else {
                n.as_f64()
                    .and_then(crate::properties::normalize_finite_f64)
                    .map(PropertyValue::Float)
            }
        }
        serde_json::Value::Null | serde_json::Value::Array(_) | serde_json::Value::Object(_) => {
            None
        }
    }
}

fn extract_typed_node_property_with_cache(
    body: &str,
    properties: Option<&PropertyMap>,
    name: &str,
    stored: &StoredProjection,
    parsed_body: &mut Option<Option<serde_json::Value>>,
) -> Option<PropertyValue> {
    if stored.entity_class != PropertyEntityClass::Node {
        return None;
    }
    if let Some(prop_val) = properties.and_then(|map| map.get(name)) {
        return Some(prop_val.clone());
    }
    let parsed = parsed_body.get_or_insert_with(|| parse_body_json_object(body));
    extract_typed_node_property_from_parsed_body(parsed.as_ref(), name, stored)
}

pub(crate) fn extract_typed_node_property(
    _conn: &Connection,
    body: &str,
    properties: Option<&PropertyMap>,
    name: &str,
    stored: &StoredProjection,
) -> rusqlite::Result<Option<PropertyValue>> {
    let mut parsed_body = None;
    Ok(extract_typed_node_property_with_cache(body, properties, name, stored, &mut parsed_body))
}

#[derive(Default)]
pub(crate) struct PendingNodeAttributeInserts {
    property_values: Vec<(i64, String, PropertyValue)>,
    eav_rows: Vec<(i64, String, String)>,
}

static BATCH_NODE_PROP_VALUE_SQL_64: std::sync::LazyLock<String> =
    std::sync::LazyLock::new(|| build_node_prop_value_insert_sql(64));

fn build_node_prop_value_insert_sql(count: usize) -> String {
    let mut sql = String::from(
        "INSERT OR REPLACE INTO canonical_property_values(\
            entity_class, write_cursor, attr_name, value_type, text_val, num_val, bool_val\
         ) VALUES ",
    );
    for idx in 0..count {
        if idx > 0 {
            sql.push(',');
        }
        let base = idx * 6 + 1;
        sql.push_str(&format!(
            "('node',?{},?{},?{},?{},?{},?{})",
            base,
            base + 1,
            base + 2,
            base + 3,
            base + 4,
            base + 5
        ));
    }
    sql
}

static BATCH_CANONICAL_ATTR_SQL_64: std::sync::LazyLock<String> =
    std::sync::LazyLock::new(|| build_canonical_attr_insert_sql(64));

fn build_canonical_attr_insert_sql(count: usize) -> String {
    let mut sql = String::from(
        "INSERT INTO canonical_attributes(write_cursor, attr_name, attr_value) VALUES ",
    );
    for idx in 0..count {
        if idx > 0 {
            sql.push(',');
        }
        let base = idx * 3 + 1;
        sql.push_str(&format!("(?{},?{},?{})", base, base + 1, base + 2));
    }
    sql
}

impl PendingNodeAttributeInserts {
    pub(crate) fn flush(&mut self, tx: &Connection) -> rusqlite::Result<()> {
        const CHUNK_SIZE: usize = 64;
        if !self.property_values.is_empty() {
            let mut bound: Vec<rusqlite::types::ToSqlOutput<'_>> =
                Vec::with_capacity(CHUNK_SIZE * 6);
            for chunk in self.property_values.chunks(CHUNK_SIZE) {
                bound.clear();
                for (cursor, name, value) in chunk {
                    let (value_type, text_val, num_val, bool_val): (
                        &str,
                        rusqlite::types::ValueRef<'_>,
                        rusqlite::types::ValueRef<'_>,
                        rusqlite::types::ValueRef<'_>,
                    ) = match value {
                        PropertyValue::String(s) => (
                            "string",
                            rusqlite::types::ValueRef::Text(s.as_bytes()),
                            rusqlite::types::ValueRef::Null,
                            rusqlite::types::ValueRef::Null,
                        ),
                        PropertyValue::Int(i) => (
                            "integer",
                            rusqlite::types::ValueRef::Null,
                            rusqlite::types::ValueRef::Integer(*i),
                            rusqlite::types::ValueRef::Null,
                        ),
                        PropertyValue::Float(f) => {
                            let norm = crate::properties::normalize_finite_f64(*f)
                                .ok_or(rusqlite::Error::InvalidQuery)?;
                            (
                                "float",
                                rusqlite::types::ValueRef::Null,
                                rusqlite::types::ValueRef::Real(norm),
                                rusqlite::types::ValueRef::Null,
                            )
                        }
                        PropertyValue::Bool(b) => (
                            "boolean",
                            rusqlite::types::ValueRef::Null,
                            rusqlite::types::ValueRef::Null,
                            rusqlite::types::ValueRef::Integer(i64::from(*b)),
                        ),
                    };
                    bound.push(rusqlite::types::ToSqlOutput::Borrowed(
                        rusqlite::types::ValueRef::Integer(*cursor),
                    ));
                    bound.push(rusqlite::types::ToSqlOutput::Borrowed(
                        rusqlite::types::ValueRef::Text(name.as_bytes()),
                    ));
                    bound.push(rusqlite::types::ToSqlOutput::Borrowed(
                        rusqlite::types::ValueRef::Text(value_type.as_bytes()),
                    ));
                    bound.push(rusqlite::types::ToSqlOutput::Borrowed(text_val));
                    bound.push(rusqlite::types::ToSqlOutput::Borrowed(num_val));
                    bound.push(rusqlite::types::ToSqlOutput::Borrowed(bool_val));
                }
                if chunk.len() == CHUNK_SIZE {
                    tx.prepare_cached(BATCH_NODE_PROP_VALUE_SQL_64.as_str())?
                        .execute(rusqlite::params_from_iter(bound.iter()))?;
                } else {
                    let sql = build_node_prop_value_insert_sql(chunk.len());
                    tx.prepare_cached(&sql)?.execute(rusqlite::params_from_iter(bound.iter()))?;
                }
            }
            self.property_values.clear();
        }
        if !self.eav_rows.is_empty() {
            let mut bound: Vec<rusqlite::types::ToSqlOutput<'_>> =
                Vec::with_capacity(CHUNK_SIZE * 3);
            for chunk in self.eav_rows.chunks(CHUNK_SIZE) {
                bound.clear();
                for (cursor, name, value) in chunk {
                    bound.push(rusqlite::types::ToSqlOutput::Borrowed(
                        rusqlite::types::ValueRef::Integer(*cursor),
                    ));
                    bound.push(rusqlite::types::ToSqlOutput::Borrowed(
                        rusqlite::types::ValueRef::Text(name.as_bytes()),
                    ));
                    bound.push(rusqlite::types::ToSqlOutput::Borrowed(
                        rusqlite::types::ValueRef::Text(value.as_bytes()),
                    ));
                }
                if chunk.len() == CHUNK_SIZE {
                    tx.prepare_cached(BATCH_CANONICAL_ATTR_SQL_64.as_str())?
                        .execute(rusqlite::params_from_iter(bound.iter()))?;
                } else {
                    let sql = build_canonical_attr_insert_sql(chunk.len());
                    tx.prepare_cached(&sql)?.execute(rusqlite::params_from_iter(bound.iter()))?;
                }
            }
            self.eav_rows.clear();
        }
        Ok(())
    }
}

#[allow(clippy::too_many_arguments)]
fn project_one_attribute(
    tx: &Connection,
    cursor: i64,
    body: &str,
    properties: Option<&PropertyMap>,
    name: &str,
    stored: &StoredProjection,
    parsed_body: &mut Option<Option<serde_json::Value>>,
    fts_dirty: Option<&mut bool>,
    pending_inserts: Option<&mut PendingNodeAttributeInserts>,
) -> rusqlite::Result<()> {
    if stored.entity_class != PropertyEntityClass::Node {
        return Ok(());
    }
    if !stored.wants_eav() && !stored.wants_property_value() {
        return Ok(());
    }
    let Some(typed_value) =
        extract_typed_node_property_with_cache(body, properties, name, stored, parsed_body)
    else {
        return Ok(());
    };
    let mut pending_inserts = pending_inserts;
    if stored.wants_property_value() {
        if let Some(sink) = pending_inserts.as_deref_mut() {
            sink.property_values.push((cursor, name.to_string(), typed_value.clone()));
        } else {
            insert_canonical_property_value(
                tx,
                PropertyEntityClass::Node,
                cursor,
                name,
                &typed_value,
            )?;
        }
    }
    if stored.wants_eav() {
        let value = property_value_to_eav_string(&typed_value);
        if stored.wants_property_fts() {
            match fts_dirty {
                Some(dirty) => {
                    if !*dirty {
                        physical_erasure::mark_dirty(tx)?;
                        *dirty = true;
                    }
                }
                None => physical_erasure::mark_dirty(tx)?,
            }
            tx.prepare_cached(
                "INSERT INTO property_search_index(attr_value, attr_name, write_cursor)
                 VALUES(?1, ?2, ?3)",
            )?
            .execute(params![value, name, cursor])?;
        }
        if let Some(sink) = pending_inserts {
            sink.eav_rows.push((cursor, name.to_string(), value));
        } else {
            tx.prepare_cached(
                "INSERT INTO canonical_attributes(write_cursor, attr_name, attr_value)
                 VALUES(?1, ?2, ?3)",
            )?
            .execute(params![cursor, name, value])?;
        }
    }
    Ok(())
}

/// 0.8.20 Slice 15e fix-3 [P2] — the leading marker byte that the vec0
/// `attr_<hex>` FILTER column prepends to every PRESENT scalar value, so that
/// PRESENT and ABSENT are DISJOINT in a NOT-NULL TEXT column.
///
/// The `''` empty-string sentinel used to mean BOTH "attribute absent" AND
/// "attribute present with value `''`", so a `status == ""` equality filter
/// false-matched every absent row. vec0 TEXT metadata is NOT-NULL-able (TC-46
/// condition #3), so absent cannot be `NULL`; instead absent stays `''` and every
/// PRESENT value `V` is encoded `enc(V) = "\x01" || V`. This is injective and
/// non-empty for ALL `V` (including `V=""`, whose encoding is the bare marker),
/// so `attr_<hex> = enc("")` matches present-empty but NEVER the `''`-absent rows.
///
/// This encoding is CONFINED to the vec0 filter column and the filter-value
/// lowering ([`vector_filter_values`]). `property_search_index` (the searchable→FTS
/// projection) and `canonical_attributes.attr_value` keep the RAW value — the FTS
/// arm distinguishes absent from present-empty by canonical_attributes row
/// EXISTENCE instead (see [`hit_attributes_pass_filter`]).
const ATTR_VEC0_PRESENT_MARKER: char = '\u{1}';

/// 0.8.20 Slice 15e fix-3 — encode a PRESENT scalar value for the vec0 filter
/// column / filter-value lowering (see [`ATTR_VEC0_PRESENT_MARKER`]). ABSENT is
/// NOT encoded (it stays the bare `''` sentinel), so this is only ever called on a
/// value known to be present.
pub(crate) fn encode_attr_vec0_present(value: &str) -> String {
    let mut s = String::with_capacity(value.len() + 1);
    s.push(ATTR_VEC0_PRESENT_MARKER);
    s.push_str(value);
    s
}

/// Encode a typed scalar property into the `vec0` TEXT metadata slot:
/// - `String(s)` -> `"\u{1}" + s` (matching legacy present-string prefix)
/// - `Bool(true)` -> `"\u{2}b:1"`, `Bool(false)` -> `"\u{2}b:0"` (disjoint from String)
/// - `Int` / `Float` / absent -> `""` sentinel (numeric filtering runs via `canonical_property_values`)
pub(crate) fn encode_property_vec0_metadata(value: Option<&PropertyValue>) -> String {
    match value {
        Some(PropertyValue::String(s)) => encode_attr_vec0_present(s),
        Some(PropertyValue::Bool(true)) => "\u{2}b:1".to_string(),
        Some(PropertyValue::Bool(false)) => "\u{2}b:0".to_string(),
        Some(PropertyValue::Int(_)) | Some(PropertyValue::Float(_)) | None => String::new(),
    }
}

pub(crate) fn scalar_attribute_sql(body: &str, path: &str) -> String {
    format!(
        "CASE WHEN json_valid({body}) THEN CASE json_type({body}, {path})
        WHEN 'true' THEN 'true' WHEN 'false' THEN 'false'
        WHEN 'null' THEN NULL WHEN 'object' THEN NULL WHEN 'array' THEN NULL
        ELSE CAST(json_extract({body}, {path}) AS TEXT) END END"
    )
}

pub(crate) fn extract_scalar_attribute_with_properties(
    conn: &Connection,
    body: &str,
    properties: Option<&PropertyMap>,
    name: &str,
    stored: &StoredProjection,
) -> rusqlite::Result<Option<String>> {
    if stored.entity_class != PropertyEntityClass::Node {
        return Ok(None);
    }
    if let Some(prop_val) = properties.and_then(|map| map.get(name)) {
        return Ok(Some(property_value_to_eav_string(prop_val)));
    }
    let path = projection_json_path(name, stored);
    let value: Option<String> = conn
        .query_row(
            &format!("SELECT {}", scalar_attribute_sql("?1", "?2")),
            params![body, path],
            |row| row.get(0),
        )
        .unwrap_or(None);
    Ok(value)
}

pub(crate) fn vector_attr_insert_fragments(
    conn: &Connection,
    body: &str,
    properties: Option<&PropertyMap>,
    start_idx: usize,
) -> rusqlite::Result<(String, String, Vec<rusqlite::types::Value>)> {
    let cols = actual_vector_attr_columns(conn)?;
    let registry = load_projection_registry(conn)?;
    let mut col_sql = String::new();
    let mut ph_sql = String::new();
    let mut values: Vec<rusqlite::types::Value> = Vec::new();
    let mut parsed_body = None;
    for (i, col) in cols.iter().enumerate() {
        let name = decode_attr_vec0_column(col).unwrap_or_default();
        let typed = match registry.get(&(PropertyEntityClass::Node, name.clone())) {
            Some(stored) if stored.roles.contains(&ProjectionRole::Filterable) => {
                extract_typed_node_property_with_cache(
                    body,
                    properties,
                    &name,
                    stored,
                    &mut parsed_body,
                )
            }
            _ => None,
        };
        let value = encode_property_vec0_metadata(typed.as_ref());
        col_sql.push_str(&format!(", {col}"));
        ph_sql.push_str(&format!(", ?{}", start_idx + i));
        values.push(rusqlite::types::Value::Text(value));
    }
    Ok((col_sql, ph_sql, values))
}

pub(crate) fn project_node_attributes(
    tx: &Connection,
    cursor: i64,
    body: &str,
    properties: Option<&PropertyMap>,
) -> rusqlite::Result<()> {
    project_node_attributes_with_registry(tx, cursor, body, properties, None)
}

pub(crate) fn project_node_attributes_with_registry(
    tx: &Connection,
    cursor: i64,
    body: &str,
    properties: Option<&PropertyMap>,
    registry: Option<&BTreeMap<(PropertyEntityClass, String), StoredProjection>>,
) -> rusqlite::Result<()> {
    project_node_attributes_with_registry_and_dirty_flag(
        tx, cursor, body, properties, registry, None,
    )
}

pub(crate) fn project_node_attributes_with_registry_and_dirty_flag(
    tx: &Connection,
    cursor: i64,
    body: &str,
    properties: Option<&PropertyMap>,
    registry: Option<&BTreeMap<(PropertyEntityClass, String), StoredProjection>>,
    fts_dirty: Option<&mut bool>,
) -> rusqlite::Result<()> {
    project_node_attributes_with_batch_sink(tx, cursor, body, properties, registry, fts_dirty, None)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn project_node_attributes_with_batch_sink(
    tx: &Connection,
    cursor: i64,
    body: &str,
    properties: Option<&PropertyMap>,
    registry: Option<&BTreeMap<(PropertyEntityClass, String), StoredProjection>>,
    mut fts_dirty: Option<&mut bool>,
    mut pending_inserts: Option<&mut PendingNodeAttributeInserts>,
) -> rusqlite::Result<()> {
    let loaded;
    let registry = match registry {
        Some(reg) => reg,
        None => {
            loaded = load_projection_registry(tx)?;
            &loaded
        }
    };
    if registry.is_empty() {
        return Ok(());
    }
    let mut parsed_body = None;
    for ((entity_class, name), stored) in registry {
        if *entity_class == PropertyEntityClass::Node {
            project_one_attribute(
                tx,
                cursor,
                body,
                properties,
                name,
                stored,
                &mut parsed_body,
                fts_dirty.as_deref_mut(),
                pending_inserts.as_deref_mut(),
            )?;
        }
    }
    Ok(())
}

pub(crate) fn project_edge_properties_with_registry(
    tx: &Connection,
    cursor: i64,
    properties: Option<&PropertyMap>,
    registry: Option<&BTreeMap<(PropertyEntityClass, String), StoredProjection>>,
) -> rusqlite::Result<()> {
    let Some(props) = properties else {
        return Ok(());
    };
    if props.is_empty() {
        return Ok(());
    }
    let loaded;
    let registry = match registry {
        Some(reg) => reg,
        None => {
            loaded = load_projection_registry(tx)?;
            &loaded
        }
    };
    for ((entity_class, name), stored) in registry {
        if *entity_class == PropertyEntityClass::Edge && stored.wants_property_value() {
            if let Some(value) = props.get(name) {
                insert_canonical_property_value(
                    tx,
                    PropertyEntityClass::Edge,
                    cursor,
                    name,
                    value,
                )?;
            }
        }
    }
    Ok(())
}

fn backfill_attribute(
    tx: &Connection,
    name: &str,
    stored: &StoredProjection,
) -> rusqlite::Result<()> {
    match stored.entity_class {
        PropertyEntityClass::Node => {
            if !stored.wants_eav() && !stored.wants_property_value() {
                return Ok(());
            }
            let rows: Vec<(i64, String, Option<PropertyMap>)> = {
                let mut stmt = tx.prepare(
                    "SELECT write_cursor, body, properties FROM canonical_nodes
                     WHERE superseded_at IS NULL AND state = 'active'",
                )?;
                let collected = stmt
                    .query_map([], |row| {
                        Ok((
                            row.get::<_, i64>(0)?,
                            row.get::<_, String>(1)?,
                            crate::properties::decode_properties_row_col(row, 2)?,
                        ))
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                collected
            };
            let mut fts_dirty = false;
            for (cursor, body, properties) in rows {
                let mut parsed_body = None;
                project_one_attribute(
                    tx,
                    cursor,
                    &body,
                    properties.as_ref(),
                    name,
                    stored,
                    &mut parsed_body,
                    Some(&mut fts_dirty),
                    None,
                )?;
            }
        }
        PropertyEntityClass::Edge => {
            if !stored.wants_property_value() {
                return Ok(());
            }
            let rows: Vec<(i64, Option<PropertyMap>)> = {
                let mut stmt = tx.prepare(
                    "SELECT write_cursor, properties FROM canonical_edges
                     WHERE superseded_at IS NULL AND properties IS NOT NULL",
                )?;
                let collected = stmt
                    .query_map([], |row| {
                        Ok((
                            row.get::<_, i64>(0)?,
                            crate::properties::decode_properties_row_col(row, 1)?,
                        ))
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                collected
            };
            for (cursor, properties) in rows {
                if let Some(value) = properties.as_ref().and_then(|map| map.get(name)) {
                    insert_canonical_property_value(
                        tx,
                        PropertyEntityClass::Edge,
                        cursor,
                        name,
                        value,
                    )?;
                }
            }
        }
    }
    Ok(())
}

/// 0.8.20 Slice 15d (R-20-PR) — is `desired` an INCOMPATIBLE/DESTRUCTIVE change
/// to a live `existing` projection? A destructive change discards an
/// expensive-to-rebuild resource and so REQUIRES an explicit `drop` (C3): a role
/// REMOVAL, dropping the `fts`/`vector` sub-target, or changing the tokenizer /
/// embedder. Purely ADDITIVE changes (adding a role, adding an `fts`/`vector`
/// sub-object) are non-destructive and applied in place.
fn is_destructive_projection_change(
    existing: &StoredProjection,
    desired: &StoredProjection,
) -> bool {
    if existing.entity_class != desired.entity_class {
        return true;
    }
    if existing.roles.iter().any(|r| !desired.roles.contains(r)) {
        return true;
    }
    if existing.fts_present
        && (!desired.fts_present || existing.fts_tokenizer != desired.fts_tokenizer)
    {
        return true;
    }
    if existing.vector_declared
        && (!desired.vector_declared || existing.vector_embedder != desired.vector_embedder)
    {
        return true;
    }
    if existing.source != desired.source {
        return true;
    }
    false
}

/// Human-readable summary of the destructive delta, surfaced in
/// [`EngineError::ProjectionDestructive`] so the caller sees WHAT it must drop.
fn describe_projection_delta(existing: &StoredProjection, desired: &StoredProjection) -> String {
    let mut parts: Vec<String> = Vec::new();
    if existing.entity_class != desired.entity_class {
        parts.push(format!(
            "entity_class changed from '{}' to '{}'",
            existing.entity_class.as_str(),
            desired.entity_class.as_str()
        ));
    }
    for r in &existing.roles {
        if !desired.roles.contains(r) {
            parts.push(format!("role '{}' removed", r.as_str()));
        }
    }
    if existing.fts_present && !desired.fts_present {
        parts.push("fts sub-target removed".to_string());
    } else if existing.fts_present && existing.fts_tokenizer != desired.fts_tokenizer {
        parts.push("fts tokenizer changed".to_string());
    }
    if existing.vector_declared && !desired.vector_declared {
        parts.push("vector sub-target removed".to_string());
    } else if existing.vector_declared && existing.vector_embedder != desired.vector_embedder {
        parts.push("vector embedder changed".to_string());
    }
    if existing.source != desired.source {
        parts.push("source path changed".to_string());
    }
    if parts.is_empty() {
        "incompatible change".to_string()
    } else {
        parts.join("; ")
    }
}

/// 0.8.20 Slice 15d (R-20-PR) — the declarative, idempotent diff+backfill apply
/// that backs [`Engine::configure_projections`]. Runs inside the caller's write
/// transaction `tx`. Order: apply `drop`s first (so a drop+re-declare in one
/// call rebuilds fresh), then diff each spec. Idempotent re-registration diffs to
/// an empty delta (`unchanged`). A destructive change without an explicit drop is
/// refused with [`EngineError::ProjectionDestructive`].
///
/// 0.8.20 Slice 20c (R-20-DR remainder) — returns `(delta, enqueued_backfill)`.
/// The second member is `true` iff [`enqueue_declared_vector_backfill`] put
/// deferred embed work on the queue, in which case the CALLER must
/// `notify_new_work()` after committing (the flag cannot ride on
/// [`ProjectionDelta`]: that is the caller-facing diff, and this is a runtime
/// signal, not part of the declaration's result).
///
/// 0.8.20 Slice 20c fix-1 (codex §9 [P2]) — and the symmetric inverse: a call
/// that removes the LAST `searchable→vector` declaration un-enrols the node kinds
/// the forward path enrolled ([`unenrol_registry_vector_node_kinds`]), on this
/// same transaction. It deletes no embedding.
///
/// 0.8.20 Slice 21 fix-1 (codex §9 round 1 [P2]) — and, beside that transition, a
/// state-keyed RECONCILIATION ([`registry_governs_an_inert_dense_arm`]) so that a
/// database already carrying an inert enrolment from before the Slice-21c role
/// gate is healed by any `configure_projections` call, not only by a
/// searchable-vector-to-none transition it may never perform. The boot arm is
/// [`reconcile_inert_vector_enrolments_on_boot`].
fn apply_projection_config(
    tx: &Connection,
    specs: &[ProjectionSpec],
    drop: &[ProjectionTarget],
    dense_arm_live: bool,
) -> Result<(ProjectionDelta, bool), EngineError> {
    // Validate up-front so a bad name aborts before any write.
    //
    // fix-6 finding [P2] — REJECT a duplicate projection `(entity_class, name)` within `specs`
    // (and a duplicate entry within `drop`) up front. The diff loop below diffs
    // every spec against the ONE pre-loop registry snapshot, so a key repeated
    // in `specs` diffed the SECOND spec against state that never saw the first
    // spec's just-persisted row: on a fresh DB `[status(searchable+fts),
    // status(rankable-only)]` reported `built=[status]` in the delta while the
    // registry ended rankable-only (which builds nothing) — the returned delta
    // DIVERGED from the persisted registry, breaking the fix-4 "accept ⟹ correct"
    // contract. A duplicate `drop` entry likewise reported the drop twice though
    // the row was removed once. A single request naming the same projection twice
    // is ambiguous/malformed, so we refuse it (rejection, not last-wins coalesce)
    // — a rejected request is a total no-op, keeping the registry and delta
    // consistent with the accepted input. A target that appears in BOTH `specs` and
    // `drop` is NOT a duplicate: that is the documented drop-then-rebuild-fresh
    // pattern (drops apply first, then the fresh spec builds), so it is allowed.
    let mut seen_spec_keys: BTreeSet<(PropertyEntityClass, &str)> = BTreeSet::new();
    for spec in specs {
        if spec.vector.as_ref().is_some_and(|vector| vector.embedder.is_some()) {
            return Err(EngineError::WriteValidation);
        }
        if !is_valid_attribute_name(&spec.name) {
            return Err(EngineError::InvalidArgument {
                msg: format!("invalid projection attribute name: {:?}", spec.name),
            });
        }
        if spec.roles.is_empty() {
            return Err(EngineError::InvalidArgument {
                msg: format!("projection '{}' declares no roles", spec.name),
            });
        }
        if let Some(source) = &spec.source {
            if !is_valid_projection_source(source) {
                return Err(EngineError::InvalidArgument {
                    msg: format!("invalid projection source path for {:?}", spec.name),
                });
            }
        }
        if !seen_spec_keys.insert((spec.entity_class, spec.name.as_str())) {
            return Err(EngineError::InvalidArgument {
                msg: format!(
                    "duplicate projection target in one request: ({}, '{}')",
                    spec.entity_class.as_str(),
                    spec.name
                ),
            });
        }
    }
    let mut seen_drop_keys: BTreeSet<(PropertyEntityClass, &str)> = BTreeSet::new();
    for target in drop {
        if !is_valid_attribute_name(&target.name) {
            return Err(EngineError::InvalidArgument {
                msg: format!("invalid projection drop name: {:?}", target.name),
            });
        }
        if !seen_drop_keys.insert((target.entity_class, target.name.as_str())) {
            return Err(EngineError::InvalidArgument {
                msg: format!(
                    "duplicate projection drop in one request: ({}, '{}')",
                    target.entity_class.as_str(),
                    target.name
                ),
            });
        }
    }

    // 0.8.20 Slice 23 (`R-20-SV`) — REJECT an `fts` or `vector` sub-object
    // declared WITHOUT the `searchable` role.
    //
    // HITL ruling 2026-07-24 (`dev/plans/plan-0.8.20.md` §11 item 4, option (b)):
    // *"it is a meaningless config; fail-fast matches the hard-reject philosophy,
    // and additive strictness is safe pre-1.0"*, to be implemented "at the next
    // `configure_projections` slice". This OVERTURNS the shipped 15d fix-4
    // position, which accepted the shape because it round-tripped faithfully.
    //
    // WHY it is meaningless: `searchable→FTS` and `searchable→vector` are TIER
    // LABELS, not roles ([`ProjectionRole`] has exactly three members). The
    // sub-objects SELECT a sub-target of `searchable`; they do not CONFER one —
    // both build predicates ([`StoredProjection::wants_property_fts`] and
    // [`StoredProjection::wants_vector`]) are conjunctions with
    // `roles.contains(Searchable)`. So without the role the declaration builds no
    // property-FTS, enrols no kind and embeds nothing: it names a sub-target of a
    // projection that does not exist. The reject is therefore keyed on the
    // ABSENCE of `searchable` and on nothing else — `filterable` / `rankable` are
    // orthogonal axes that neither supply nor substitute for it.
    //
    // FAMILY: [`EngineError::WriteValidation`], per decision #18 (0.8.20 Slice 22)
    // — the write-SHAPE boundary is ONE family, and this is a shape rejection.
    // Deliberately a SEPARATE loop from the name checks above: those are NAME
    // rejections that keep `InvalidArgument { msg }` because the message naming
    // the offending value is the caller's only handle on it. `dev/design/errors.md`
    // ("Validation boundary") states that split; keeping the two loops apart keeps
    // the split visible in the code and this change one-line-reversible.
    //
    // KNOWN COST (TC-95/TC-98, HITL-deferred): `WriteValidation` is a UNIT
    // variant, so this refusal cannot name WHICH spec in `specs` was invalid —
    // strictly worse than the name rejections above. Recorded, not worked around.
    for spec in specs {
        if spec.entity_class == PropertyEntityClass::Edge
            && (spec.roles.contains(&ProjectionRole::Searchable)
                || spec.roles.contains(&ProjectionRole::Rankable)
                || spec.source.is_some())
        {
            return Err(EngineError::WriteValidation);
        }
        if !spec.roles.contains(&ProjectionRole::Searchable)
            && (spec.fts.is_some() || spec.vector.is_some())
        {
            return Err(EngineError::WriteValidation);
        }
        if let Some(kinds) = spec.vector.as_ref().and_then(|vector| vector.kinds.as_ref()) {
            for kind in kinds {
                if kind.trim().is_empty()
                    || kind.contains('\0')
                    || kind.contains('\x1e')
                    || kind == "edge_fact"
                {
                    return Err(EngineError::WriteValidation);
                }
            }
        }
    }

    // A destructive source change retains the normal drop-first error precedence.
    // Check the pre-drop registry before inspecting a proposed source's backfill
    // rows; otherwise a composite at that source could mask ProjectionDestructive.
    let pre_drop = load_projection_registry(tx).map_err(|_| EngineError::Storage)?;
    let mut refresh_vector_attributes = false;
    for spec in specs {
        let desired = StoredProjection::from_spec(spec);
        if let Some(existing) = pre_drop.get(&(spec.entity_class, spec.name.clone())) {
            let replacing = drop
                .iter()
                .any(|target| target.entity_class == spec.entity_class && target.name == spec.name);
            if !replacing && is_destructive_projection_change(existing, &desired) {
                return Err(EngineError::ProjectionDestructive {
                    name: spec.name.clone(),
                    delta: describe_projection_delta(existing, &desired),
                });
            }
            if replacing
                && desired.entity_class == PropertyEntityClass::Node
                && existing.source != desired.source
                && desired.roles.contains(&ProjectionRole::Filterable)
            {
                refresh_vector_attributes = true;
            }
        }
    }

    // A declared nested source is scalar-only. Validate the complete backfill
    // set before any registry mutation so a composite terminal rolls the whole
    // configuration request back with the existing write-validation family.
    for spec in specs {
        let desired = StoredProjection::from_spec(spec);
        validate_projection_source_backfill(tx, &spec.name, &desired)?;
    }

    let mut delta = ProjectionDelta::default();

    // 0.8.20 Slice 20c fix-1 (codex §9 [P2]) — snapshot "is the dense arm
    // declared?" BEFORE any registry mutation. Together with the same read taken
    // after them it identifies the ONE transition that owns the inverse of this
    // slice's enrolment: declared -> not-declared. See
    // [`unenrol_registry_vector_node_kinds`] for why the inverse is keyed to that
    // TRANSITION rather than to the bare post-state.
    let vector_declared_before =
        vector_projection_declared(tx).map_err(|_| EngineError::Storage)?;

    // (1) Explicit drops. Omission never drops (C3); only this list does.
    let before_drop = load_projection_registry(tx).map_err(|_| EngineError::Storage)?;
    for target in drop {
        let key = (target.entity_class, target.name.clone());
        if before_drop.contains_key(&key) {
            clear_attribute_projection(tx, target.entity_class, &target.name)
                .map_err(|_| EngineError::Storage)?;
            remove_projection_row(tx, target.entity_class, &target.name)
                .map_err(|_| EngineError::Storage)?;
            delta.dropped.push(target.clone());
        }
        // dropping an absent projection is an idempotent no-op, not an error.
    }

    // (2) Diff each spec against the post-drop registry.
    let current = load_projection_registry(tx).map_err(|_| EngineError::Storage)?;
    for spec in specs {
        let desired = StoredProjection::from_spec(spec);
        let key = (spec.entity_class, spec.name.clone());
        let target = ProjectionTarget::new(spec.name.clone(), spec.entity_class);
        match current.get(&key) {
            Some(existing) if existing == &desired => {
                // Idempotent re-registration — no-op (the keystone acceptance).
            }
            Some(existing) => {
                if is_destructive_projection_change(existing, &desired) {
                    return Err(EngineError::ProjectionDestructive {
                        name: spec.name.clone(),
                        delta: describe_projection_delta(existing, &desired),
                    });
                }
                persist_projection_row(tx, &spec.name, &desired)
                    .map_err(|_| EngineError::Storage)?;
                let eav_or_cpv_changed = existing.roles != desired.roles
                    || existing.fts_present != desired.fts_present
                    || existing.fts_tokenizer != desired.fts_tokenizer
                    || existing.source != desired.source
                    || existing.entity_class != desired.entity_class;
                if eav_or_cpv_changed {
                    clear_attribute_projection(tx, spec.entity_class, &spec.name)
                        .map_err(|_| EngineError::Storage)?;
                    backfill_attribute(tx, &spec.name, &desired)
                        .map_err(|_| EngineError::Storage)?;
                }
                if desired.wants_eav()
                    || (desired.entity_class == PropertyEntityClass::Edge
                        && desired.wants_property_value())
                {
                    delta.built.push(target.clone());
                }
                // 0.8.20 Slice 15e fix-2 finding 2 [P2] — this arm ONLY runs when
                // the registry row actually CHANGED (`existing != desired`), so the
                // delta MUST reflect that change; otherwise an accepted mutation
                // reports `unchanged = true` — a no-op lie to SDK callers. The prior
                // `&& !existing.has_deferred()` guard suppressed a deferred-ONLY
                // change (e.g. `rankable` → `rankable + vector`, which builds no EAV
                // so `built` stays empty): the row persisted but `delta` came back
                // empty. Mirror the fresh-registration push (`if
                // desired.has_deferred()`). Every valid non-empty spec has
                // `wants_eav()` OR `has_deferred()`, so on a real change at least one
                // of `built`/`deferred` is now populated ⇒ `unchanged` can never be
                // `true` on a persisted change. A genuine no-op (identical spec)
                // takes the idempotent arm above and is untouched.
                if desired.has_deferred() {
                    delta.deferred.push(target.clone());
                }
            }
            None => {
                persist_projection_row(tx, &spec.name, &desired)
                    .map_err(|_| EngineError::Storage)?;
                clear_attribute_projection(tx, spec.entity_class, &spec.name)
                    .map_err(|_| EngineError::Storage)?;
                backfill_attribute(tx, &spec.name, &desired).map_err(|_| EngineError::Storage)?;
                if desired.wants_eav()
                    || (desired.entity_class == PropertyEntityClass::Edge
                        && desired.wants_property_value())
                {
                    delta.built.push(target.clone());
                }
                if desired.has_deferred() {
                    delta.deferred.push(target);
                }
            }
        }
    }

    // 0.8.20 Slice 15e — after the registry mutations, reconcile the live vec0
    // shape with the (possibly changed) `filterable` set: a NON-DESTRUCTIVE
    // reshape adds/removes the `attr_<hex>` pre-KNN columns preserving every
    // row's embedding (TC-46, HITL Option 1). Runs on the caller's write
    // transaction, so the reshape commits atomically with the registry row. On an
    // idempotent re-registration the desired set equals the live set, so this is a
    // no-op (vec0 untouched) and `delta.unchanged` above is unaffected. Skipped
    // when there is no embedder profile (⇒ no `vector_default` to reshape).
    if let Ok(dimension) = default_profile_dimension(tx) {
        if refresh_vector_attributes {
            refresh_vector_attr_values(tx, dimension).map_err(|_| EngineError::Storage)?;
        } else {
            reconcile_vector_attr_columns(tx, dimension).map_err(|_| EngineError::Storage)?;
        }
    }

    delta.unchanged =
        delta.built.is_empty() && delta.dropped.is_empty() && delta.deferred.is_empty();

    // 0.8.20 Slice 20c (R-20-DR remainder) — THE C4 RIDER. Everything above has
    // only *persisted* the `searchable→vector` declaration and pushed its name
    // onto `delta.deferred`. Acknowledging deferred work and then dropping it on
    // the floor is what made `drain` a FALSE-READY barrier; this call is where the
    // deferred work is actually enqueued onto the runtime `drain` waits on.
    //
    // fix-1 (codex §9 [P2]) — and its SYMMETRIC INVERSE, on the same
    // transaction. If this call removed the last `searchable→vector` declaration,
    // un-enrol the node kinds the forward path enrols; otherwise enrolment is a
    // one-way door and the write path keeps embedding for a projection the
    // registry no longer declares.
    let previous_custom_kinds = declared_custom_vector_kinds_from(&pre_drop);
    let post_registry = load_projection_registry(tx).map_err(|_| EngineError::Storage)?;
    let current_custom_kinds = declared_custom_vector_kinds_from(&post_registry);
    let vector_declared_after = post_registry.values().any(StoredProjection::wants_vector);
    if vector_declared_after {
        for removed_kind in previous_custom_kinds.difference(&current_custom_kinds) {
            prune_dense_rows_for_custom_kind(tx, removed_kind).map_err(|_| EngineError::Storage)?;
            tx.execute(
                "DELETE FROM _fathomdb_vector_kinds WHERE kind = ?1 AND kind <> 'edge_fact'",
                [removed_kind],
            )
            .map_err(|_| EngineError::Storage)?;
        }
    }
    let enqueued = if vector_declared_after {
        delta.vector_unsupported_kinds =
            unsupported_vector_kinds(tx).map_err(|_| EngineError::Storage)?;
        if dense_arm_live {
            for kind in &current_custom_kinds {
                register_vector_kind(tx, kind).map_err(|_| EngineError::Storage)?;
            }
            enqueue_declared_vector_backfill(tx).map_err(|_| EngineError::Storage)?
        } else {
            false
        }
    } else {
        if vector_declared_before
            || registry_governs_an_inert_dense_arm(tx).map_err(|_| EngineError::Storage)?
        {
            unenrol_registry_vector_node_kinds(tx).map_err(|_| EngineError::Storage)?;
        }
        false
    };
    Ok((delta, enqueued))
}

impl Engine {
    /// 0.8.20 Slice 15d (R-20-PR / C-1) — the projection registry as a
    /// DECLARATIVE, IDEMPOTENT apply. The engine is the SOLE projection authority
    /// (Q3): it diffs the supplied `specs` against the durable registry and
    /// backfills the difference in ONE transaction. Cheap projections
    /// (`filterable`, `searchable→FTS`) are built same-transaction; `rankable`
    /// and the `searchable→vector` sub-target are PERSISTED but deferred (F9 /
    /// Slice 20) — declaring them never errors (graceful-absent, Q6a).
    ///
    /// 0.8.20 Slice 23 (`R-20-SV`) — **SPEC VALIDATION.** A spec that carries an
    /// `fts` or `vector` sub-object WITHOUT [`ProjectionRole::Searchable`] is an
    /// INVALID SPEC and is refused with [`EngineError::WriteValidation`] (HITL
    /// 2026-07-24; see [`apply_projection_config`] for the full rationale). A
    /// rejected request is a TOTAL no-op. `read_projections` is unaffected — it
    /// is a pure read — so a LEGACY row in that shape still reports verbatim but
    /// can no longer be re-applied.
    ///
    /// `drop` is EXPLICIT (C3, `api-surface.md:27`): omission of a live
    /// projection from `specs` does NOT drop it; removal requires naming it in
    /// `drop`. An incompatible/destructive change to a live projection that is
    /// NOT in `drop` is refused with [`EngineError::ProjectionDestructive`], the
    /// destructive delta surfaced — never silent data loss. Re-applying an
    /// unchanged spec diffs to a no-op ([`ProjectionDelta::unchanged`]).
    ///
    /// Pair with [`Engine::read_projections`] to see current state before
    /// applying.
    pub fn configure_projections(
        &self,
        specs: &[ProjectionSpec],
        drop: &[ProjectionTarget],
    ) -> Result<ProjectionDelta, EngineError> {
        let _operation = self.ensure_open()?;
        // Settle in-flight async projection work first. The worker commits on its
        // own connection with `BEGIN IMMEDIATE`; a backfill issued in that write
        // window would SQLITE_BUSY.
        self.drain_for_non_embedding_mutation()?;

        // The backfill is gated on a usable dense runtime. Without one, the
        // declaration persists and defers rather than queueing unsafe work. A
        // later approved open grafts it; idempotent apply remains a repair door.
        let dense_arm_live = self.usable_dense_runtime();
        let (delta, enqueued_backfill) = {
            let mut connection = self.connection.lock().map_err(|_| EngineError::Storage)?;
            let connection = connection.as_mut().ok_or(EngineError::Closing)?;
            erasure_queue::guard_admin(connection)?;
            dependency_closure::maintain_before_writer(connection)?;
            let tx = connection
                .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
                .map_err(|_| EngineError::Storage)?;
            crate::frozen_read::require_clean_visibility(&tx)?;
            dependency_closure::guard_no_pending_physical(&tx)?;
            let applied = apply_projection_config(&tx, specs, drop, dense_arm_live)?;
            if !applied.0.unchanged {
                projection_generation::transition(
                    &tx,
                    ProjectionGenerationOriginV1::Configuration,
                )?;
            }
            tx.commit().map_err(|_| EngineError::Storage)?;
            applied
        };
        // 0.8.20 Slice 20c (R-20-DR remainder) — the C4 rider's second half. The
        // enrolment + terminal-clear committed above; now WAKE the dispatcher, or
        // it sleeps on `pending_scan == false` and the very next `drain` burns its
        // whole timeout waiting for work nobody scheduled. `drain` itself stays
        // PASSIVE (a barrier, never a trigger) — the notify belongs here, on the
        // enqueue side. Deliberately after the connection guard is dropped: the
        // dispatcher immediately opens its own connection to scan.
        if enqueued_backfill {
            self.projection_runtime.notify_new_work();
        }
        self.counters.record_admin();
        Ok(delta)
    }

    /// 0.8.20 Slice 15d (R-20-PR) — read the current projection registry (C5
    /// introspection: `read.projections`). Returns every declared
    /// [`ProjectionSpec`] sorted by name, so a caller can inspect current state
    /// (and the destructive delta a change would cause) BEFORE applying. Pure
    /// read; never mutates.
    ///
    /// 0.8.20 Slice 20 (R-20-DR) — this is ALSO the surface that populates the
    /// engine-set [`ProjectionVector::dense_readiness`] READ METADATA. It is
    /// derived here, on the way out (see [`derive_dense_readiness`]); the durable
    /// registry stores no readiness. Only a spec that declares the
    /// `searchable→vector` sub-object carries one — `filterable` and
    /// `searchable→FTS` are same-transaction and have no readiness axis.
    pub fn read_projections(&self) -> Result<Vec<ProjectionSpec>, EngineError> {
        let _operation = self.ensure_open()?;
        let connection = self.connection.lock().map_err(|_| EngineError::Storage)?;
        let connection = connection.as_ref().ok_or(EngineError::Closing)?;
        let registry = load_projection_registry(connection).map_err(|_| EngineError::Storage)?;
        // Derived ONCE per call, so every vector projection in one read reports a
        // consistent readiness (they are all served by the one vector pipeline).
        // Skipped entirely when no vector projection is declared, keeping the
        // no-vector default path free of the extra probe.
        let mut readiness: Option<DenseReadiness> = None;
        let mut specs: Vec<ProjectionSpec> =
            registry.iter().map(|((_, name), stored)| stored.to_spec(name)).collect();
        specs.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.entity_class.cmp(&b.entity_class)));
        for spec in &mut specs {
            if let Some(vector) = spec.vector.as_mut() {
                let value = match readiness {
                    Some(value) => value,
                    None => {
                        let value =
                            derive_dense_readiness(connection, self.usable_dense_runtime())?;
                        readiness = Some(value);
                        value
                    }
                };
                vector.dense_readiness = Some(value);
            }
        }
        Ok(specs)
    }
}

/// 0.8.20 Slice 20c fix-1 (codex §9 [P2] "Stop embedding after vector projection
/// drops") — **the inverse of [`enqueue_declared_vector_backfill`]'s enrolment.**
///
/// Slice 20c gave `_fathomdb_vector_kinds` its first governed-call-reachable
/// writer for a NODE kind (before it, the only one was the `#[doc(hidden)]`
/// `configure_vector_kind_for_test` hook). Forward without reverse is the defect:
/// after `drop`ping the last `searchable→vector` declaration,
/// [`project_canonical_node_row`]'s `kind_is_vector_indexed` gate and
/// [`connection_has_pending_projection_work`] both still see the enrolment, so
/// subsequent writes keep enqueueing embeds and `drain` keeps waiting on work for
/// a projection [`Engine::read_projections`] no longer reports.
///
/// # It DELETES NO EMBEDDING — that is the point
///
/// The shipped drop arm ([`clear_attribute_projection`] +
/// [`remove_projection_row`]) has never touched vec0, `_fathomdb_vector_rows` or
/// `_fathomdb_vector_kinds`, so "vectors already at rest survive a drop" is
/// ALREADY the shipped contract. Removing one registry row PRESERVES it; deleting
/// embeddings would be the destructive delta, and is not done here.
///
/// # Why keyed to the TRANSITION, not to the bare post-state
///
/// The rule is "this call removed the last vector declaration"
/// (`declared_before && !declared_after`), not "no vector declaration exists
/// now". A workspace can hold enrolments this registry never made — the test hook
/// does exactly that, and several shipped suites enrol a kind through it and then
/// declare an unrelated `filterable`-only projection (e.g.
/// `slice15e_prekn_filterable`). Firing on the bare post-state would un-enrol
/// those and silently kill a dense arm the registry never owned. In production
/// the two readings coincide: before this slice
/// `production_vector_kind_surface=[]`, so a node kind can only be enrolled
/// because a `searchable→vector` declaration existed.
///
/// It is still STATE-keyed, not delta-keyed: both members are reads of the
/// registry, never "was this spec new". Re-applying the same drop finds
/// `declared_before == false` and is a total no-op, and nothing re-enrols it
/// ([`Engine::enrol_vector_kind_if_declared`] is gated on
/// [`vector_projection_declared`]).
///
/// # 0.8.20 Slice 21 fix-1 — a SECOND, narrower authorisation now exists
///
/// The reasoning above is why the bare post-state cannot authorise this DELETE,
/// and it still stands. What it does not cover is a database that ran the
/// PRE-Slice-21c code and enrolled node kinds off a `{filterable, vector}`
/// declaration: there the registry DID own the enrolment, and no transition will
/// ever fire for it. [`registry_governs_an_inert_dense_arm`] adds exactly that
/// case — positively conditioned on the registry existing AND declaring a
/// `vector` sub-object AND declaring no `searchable→vector` projection, which is
/// strictly narrower than the bare post-state and in particular excludes every
/// workspace whose enrolment the registry never made. Its callers are
/// [`reconcile_inert_vector_enrolments_on_boot`] and the drop arm of
/// [`apply_projection_config`].
///
/// # `'edge_fact'` is excluded, deliberately
///
/// [`project_canonical_edge_row`] (G11) auto-registers `'edge_fact'` off the
/// presence of an edge BODY, unconditionally and independently of the projection
/// registry. That lifecycle predates this slice and is not the registry's to end,
/// so a node-projection drop must not take the edge dense arm down with it.
///
/// # What it deliberately does NOT do
///
/// It touches no `_fathomdb_projection_terminal` row and no readiness watermark.
/// A row enqueued-but-not-yet-embedded when the drop lands keeps its absent
/// terminal, which pins the watermark below it — harmless, because both the
/// scheduler and the pending-work probe join `_fathomdb_vector_kinds` and so no
/// longer see it, and it is precisely what lets a later RE-declaration pick the
/// row up again instead of stranding it.
fn prune_dense_rows_for_custom_kind(tx: &Connection, kind: &str) -> rusqlite::Result<()> {
    if kind == "edge_fact" || vector_storage::kind_is_builtin_vector_committable(kind) {
        return Ok(());
    }
    let cursors: Vec<i64> = {
        let mut stmt = tx.prepare(
            "SELECT write_cursor FROM canonical_nodes WHERE kind = ?1
             UNION
             SELECT write_cursor FROM _fathomdb_vector_rows WHERE kind = ?1",
        )?;
        let rows = stmt.query_map([kind], |row| row.get::<_, i64>(0))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    if cursors.is_empty() {
        return Ok(());
    }
    physical_erasure::mark_dirty(tx)?;
    let has_vector_default: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'vector_default')",
        [],
        |row| row.get(0),
    )?;
    for cursor in cursors {
        if has_vector_default {
            vector_storage::delete_vector_partition_row(tx, cursor)?;
        }
        tx.prepare_cached("DELETE FROM _fathomdb_vector_rows WHERE write_cursor = ?1")?
            .execute([cursor])?;
        tx.prepare_cached(
            "DELETE FROM _fathomdb_vector_spans WHERE vector_rowid = ?1 OR write_cursor = ?1",
        )?
        .execute([cursor])?;
    }
    Ok(())
}

fn unenrol_registry_vector_node_kinds(tx: &Connection) -> rusqlite::Result<()> {
    let enrolled_kinds: Vec<String> = {
        let mut stmt =
            tx.prepare("SELECT kind FROM _fathomdb_vector_kinds WHERE kind <> 'edge_fact'")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    for kind in &enrolled_kinds {
        prune_dense_rows_for_custom_kind(tx, kind)?;
    }
    tx.execute("DELETE FROM _fathomdb_vector_kinds WHERE kind <> 'edge_fact'", [])?;
    Ok(())
}

/// 0.8.20 Slice 21 fix-1 (codex §9 round 1 `[P2]`, ledger `TC-71`) — **does the
/// registry GOVERN the dense arm while declaring none?** The narrow,
/// positively-conditioned predicate that authorises
/// [`unenrol_registry_vector_node_kinds`] on a bare STATE rather than on the
/// `declared_before && !declared_after` transition.
///
/// # Why a state-keyed authorisation exists at all
///
/// Slice 21c gated the dense arm on the `searchable` ROLE, which closes the three
/// FORWARD doors. It cannot reach a database that already ran the old code: those
/// node kinds are already in `_fathomdb_vector_kinds`, and
///
/// - [`Engine::vector_kind_needs_enrolment`] returns early the moment
///   [`kind_is_vector_indexed`] is true, so it never consults the new role-aware
///   predicate for an EXISTING registration; and
/// - [`project_canonical_node_row`] gates the embed enqueue solely on registry
///   membership (deliberately — that is the hot write path, and the decision is
///   meant to live upstream).
///
/// So without this, upgrading does not actually stop the billable, unexpected
/// embeddings for exactly the population TC-71 was raised for — the finding's
/// whole harm survives the fix unless the user happens to perform a
/// searchable-vector-to-none transition later.
///
/// # THE TRAP: why it is not `!vector_projection_declared`
///
/// [`vector_projection_declared`] answers `false` when the registry table is
/// ABSENT (pre-step-24) or merely EMPTY — which is every LEGACY database, many of
/// which have a legitimately working dense arm enrolled by other means (the
/// `#[doc(hidden)]` `configure_vector_kind_for_test` hook is one; before this
/// slice `production_vector_kind_surface=[]`, but a workspace is not obliged to
/// have reached its enrolment through the registry). Un-enrolling on that bare
/// negative would silently switch vector search OFF for all of them — a far worse
/// regression than TC-71 itself. So the rule is POSITIVE on all three counts:
///
///   1. `_fathomdb_projection_registry` EXISTS; **and**
///   2. at least one row carries a `vector` sub-object (`vector_declared = 1`) —
///      someone actually asked for a dense arm through the registry, which is
///      precisely what identifies the affected population; **and**
///   3. NO projection satisfies [`StoredProjection::wants_vector`], i.e. none of
///      them is `searchable`.
///
/// Condition 2 is the load-bearing one. It leaves untouched a registry-governed
/// database that declares no `vector` sub-object at all but holds enrolments from
/// a pre-registry era (`slice15e_prekn_filterable` is exactly that shape). Being
/// conservative here is the correct direction: never destroy a working dense arm.
///
/// Conditions 1+2 are the SAME two `prepare_cached` `EXISTS` probes
/// [`vector_projection_declared`] opens with, so a workspace that never declared
/// a `vector` sub-object — the overwhelmingly common shape — pays nothing beyond
/// them and never reaches the typed [`load_projection_registry`] read. Condition 3
/// is delegated to [`vector_projection_declared`] verbatim rather than re-derived,
/// so the authorisation and the gate cannot drift.
fn registry_governs_an_inert_dense_arm(conn: &Connection) -> rusqlite::Result<bool> {
    // (1) the registry must EXIST. A pre-step-24 database has no registry at all
    // and is therefore not registry-governed — hands off.
    let table_exists: bool = conn
        .prepare_cached(
            "SELECT EXISTS(
                 SELECT 1 FROM sqlite_master
                 WHERE type = 'table' AND name = '_fathomdb_projection_registry'
             )",
        )?
        .query_row([], |row| row.get(0))?;
    if !table_exists {
        return Ok(false);
    }
    // (2) …and it must actually DECLARE a `vector` sub-object somewhere. An empty
    // or vector-less registry governs no dense arm, so any enrolment present came
    // from outside it and is not ours to remove.
    let any_vector_subobject: bool = conn
        .prepare_cached(
            "SELECT EXISTS(SELECT 1 FROM _fathomdb_projection_registry WHERE vector_declared = 1)",
        )?
        .query_row([], |row| row.get(0))?;
    if !any_vector_subobject {
        return Ok(false);
    }
    // (3) …while declaring no `searchable→vector` projection. THE predicate,
    // reused, so this can never disagree with the gate the write path applies.
    Ok(!vector_projection_declared(conn)?)
}

/// 0.8.20 Slice 21 fix-1 (codex §9 round 1 `[P2]`) — the BOOT arm of the
/// reconciliation: on every open, bring an already-enrolled inert vector kind
/// into agreement with the role-aware decision, so an affected database
/// self-heals without the user calling anything. Returns `true` iff it un-enrolled
/// something.
///
/// Authorised by [`registry_governs_an_inert_dense_arm`] (read that for the trap
/// this must not fall into), and performed by
/// [`unenrol_registry_vector_node_kinds`] — the SAME writer the drop inverse uses,
/// so `'edge_fact'` is excluded (G11 auto-registers it off the presence of an edge
/// body, independently of the projection registry) and **no embedding is deleted**.
///
/// # It mirrors the drop inverse exactly, because that inverse does nothing else
///
/// `apply_projection_config`'s drop arm is a single call to
/// [`unenrol_registry_vector_node_kinds`]: no terminal record is touched, no
/// readiness watermark is rewound, no row is un-stranded, and nothing is notified
/// (it returns `enqueued = false`). So leaving the database in "the state a drop
/// transition would have left it in" is exactly that one `DELETE`, and there is
/// no second half to mirror.
///
/// # Cheap when there is nothing to do, and idempotent
///
/// A workspace with no `vector` sub-object pays only the two cached `EXISTS`
/// probes the authorisation opens with. When the authorisation DOES fire, a third
/// cached `EXISTS` checks whether any node kind is actually enrolled, so the
/// steady state after the first healing open is a pure READ — no write
/// transaction, no `DELETE`, nothing to oscillate. `DELETE … WHERE kind <>
/// 'edge_fact'` is a single statement, hence atomic on its own; no explicit
/// transaction is opened around it.
///
/// # Placement
///
/// Runs inside `open_locked` on the writer connection, single-threaded, before
/// readers and the projection workers spawn — alongside the other boot
/// reconciliations ([`rederive_projections_on_boot`],
/// [`reconcile_vector_attr_columns`]) and therefore BEFORE
/// [`run_vector_equivalence_probe`], which is deliberate: on a database whose only
/// enrolment was the inert one, reconciling first leaves `_fathomdb_vector_kinds`
/// empty, so the probe correctly finds no dense arm to guard and the healing open
/// spends no embed calls at all.
///
/// # Not a data migration
///
/// It removes a registration row inside ONE live database to match that
/// database's own declarations. It converts no row across a version step; the
/// reconciliation itself introduces no migration.
pub(crate) fn reconcile_inert_vector_enrolments_on_boot(
    conn: &Connection,
) -> rusqlite::Result<bool> {
    let tx = crate::frozen_read::begin_visibility_writer(conn)?;
    let conn = &tx;
    if !registry_governs_an_inert_dense_arm(conn)? {
        return Ok(false);
    }
    // Nothing enrolled beyond the G11 edge arm ⇒ nothing to do. Keeps the steady
    // state a pure read instead of a no-op write transaction on every open.
    let any_node_kind: bool = conn
        .prepare_cached(
            "SELECT EXISTS(SELECT 1 FROM _fathomdb_vector_kinds WHERE kind <> 'edge_fact')",
        )?
        .query_row([], |row| row.get(0))?;
    if !any_node_kind {
        return Ok(false);
    }
    unenrol_registry_vector_node_kinds(conn)?;
    tx.commit()?;
    Ok(true)
}

/// 0.8.20 Slice 20c (R-20-DR remainder) — is ANY `searchable→vector` projection
/// declared in the durable registry?
///
/// This is the corpus-wide "the dense arm is live" predicate. It is corpus-wide
/// rather than per-attribute for the same reason [`derive_dense_readiness`] is:
/// Slice 15d persists the `searchable→vector` sub-object but defers building any
/// per-attribute embedding, so every declared vector projection is served by the
/// ONE engine vector pipeline. When per-attribute embedding lands, this is where
/// the scoping goes — the same seam as readiness.
///
/// Safe on a pre-step-24 schema (the registry table is created by step 24): an
/// absent table means nothing is declared, not an error. Mirrors the guard in
/// [`load_projection_registry`], and uses `prepare_cached` because the write path
/// calls this once per un-registered-kind row.
///
/// # 0.8.20 Slice 21c (ledger `TC-71`) — it requires the `searchable` ROLE
///
/// This used to answer `EXISTS(… WHERE vector_declared = 1)`, reading the stored
/// `vector` sub-object and never the `roles` column. But the sub-object SELECTS
/// a sub-target of `searchable`; it does not confer one (exactly as `fts` does
/// not — see [`StoredProjection::wants_property_fts`]). So
/// `{roles: [filterable], vector: {}}`, which Slice 15d documents as
/// inert-but-round-trippable, turned the dense arm ON in any session with a live
/// embedder: it enrolled node kinds, backfilled the corpus, and made every later
/// write of those kinds enqueue an embedding. Wasted embed work and unexpected
/// vectors at rest for a projection meant to do nothing. The answer now comes
/// from [`StoredProjection::wants_vector`], the ONE predicate, so the three
/// gated paths cannot drift.
///
/// **This flips the forward AND inverse arms of [`apply_projection_config`] at
/// once**, which is a real semantic consequence and not an accident: demoting
/// the last `{searchable, vector}` projection to `{filterable, vector}` (or
/// dropping it while an inert `{filterable, vector}` sibling survives) now reads
/// `declared → not-declared` and therefore UN-ENROLS, where before the surviving
/// `vector_declared = 1` row masked the transition and the write path kept
/// embedding. Pinned in `tests/slice21c_vector_role_gate.rs`.
///
/// # Why the cheap `EXISTS` survives as a pre-filter
///
/// The write path calls this once per un-registered-kind row, and the
/// overwhelmingly common shape is a workspace that declared no `vector`
/// sub-object at all. `EXISTS(… vector_declared = 1)` is a NECESSARY condition
/// for [`StoredProjection::wants_vector`], so keeping it as a fast negative
/// leaves that workspace paying exactly the two cached `EXISTS` probes it paid
/// before — no typed load, no `BTreeMap`, no uncached `prepare`. Only a
/// workspace that HAS a `vector` sub-object somewhere pays the
/// [`load_projection_registry`] read, and there the registry is a handful of
/// app-declared rows; in the ordinary `searchable→vector` case the kind is
/// enrolled after the first probe and `kind_is_vector_indexed` short-circuits
/// this call entirely from then on.
pub(crate) fn vector_projection_declared(conn: &Connection) -> rusqlite::Result<bool> {
    let table_exists: bool = conn
        .prepare_cached(
            "SELECT EXISTS(
                 SELECT 1 FROM sqlite_master
                 WHERE type = 'table' AND name = '_fathomdb_projection_registry'
             )",
        )?
        .query_row([], |row| row.get(0))?;
    if !table_exists {
        return Ok(false);
    }
    // Fast negative: no `vector` sub-object anywhere ⇒ certainly no dense arm.
    let any_vector_subobject: bool = conn
        .prepare_cached(
            "SELECT EXISTS(SELECT 1 FROM _fathomdb_projection_registry WHERE vector_declared = 1)",
        )?
        .query_row([], |row| row.get(0))?;
    if !any_vector_subobject {
        return Ok(false);
    }
    // `roles` is persisted as a comma-joined sorted string, so it is not a
    // trustworthy SQL predicate (a `LIKE` would match a forward-compat token that
    // merely CONTAINS a role spelling). Answer through the typed registry and the
    // ONE predicate instead.
    Ok(load_projection_registry(conn)?.values().any(StoredProjection::wants_vector))
}

/// 0.8.20 Slice 20c (R-20-DR remainder) — enrol `kind` in the vector pipeline.
///
/// `INSERT OR IGNORE`, so it is idempotent and never disturbs an existing
/// registration's `profile`/`created_at`. Same statement shape the G11 edge path
/// uses for `'edge_fact'` ([`project_canonical_edge_row`]).
pub(crate) fn register_vector_kind(tx: &Connection, kind: &str) -> rusqlite::Result<()> {
    tx.execute(
        "INSERT OR IGNORE INTO _fathomdb_vector_kinds(kind, profile, created_at)
         VALUES(?1, ?2, 0)",
        params![kind, DEFAULT_VECTOR_PROFILE],
    )?;
    Ok(())
}

/// 0.8.20 Slice 20c (R-20-DR remainder) — **the flush barrier's enqueue half**
/// (`api-surface.md` **C4** rider: `drain` is a barrier, not a trigger, so
/// deferred/backfill rows must be enqueued on the same projection runtime `drain`
/// waits on).
///
/// Runs on the caller's `configure_projections` write transaction, AFTER the
/// registry mutations, so the enrolment + re-enqueue commit atomically with the
/// declaration that caused them. Returns `true` iff work was enqueued — the
/// caller must then `notify_new_work()` (after the commit; the dispatcher opens
/// its own connection).
///
/// # The defect this closes
///
/// `project_canonical_node_row` writes a PERMANENT `'up_to_date'` terminal for
/// any row whose kind was not vector-registered *at write time*, and before this
/// slice NOTHING but the `#[doc(hidden)]` test hook ever registered a node kind
/// (`slice-G0-design.md`: `production_vector_kind_surface=[]`). So the ordinary
/// "turn the dense arm on over an existing corpus" flow — write rows, then
/// declare `searchable→vector` — left every row terminally marked done with no
/// vector and no way to get one short of an operator `rebuild`. Both
/// `drain`/`wait_for_idle` and `derive_dense_readiness` read that terminal
/// through [`connection_has_pending_projection_work`], so the corpus reported
/// `ready` while nothing would ever embed it.
///
/// # Shape (deliberately the `run_rebuild` shape, scoped)
///
/// `run_rebuild` truncates the readiness terminals and rewinds the projection
/// cursor so the scheduler re-walks the corpus. This does the same, but scoped to
/// the rows the declaration newly covers, and it does NOT truncate anything else:
///
/// 1. enrol every vector-eligible node kind present in `canonical_nodes`
///    (`row_kind IN ('leaf','coverage')` — the `index_targets_for_row_kind`
///    vector-eligibility predicate; `graph` rows are lexically searchable but
///    never embedded, so enrolling on them would silently start embedding
///    structural rows) **that the vector writer can commit**
///    ([`kind_is_vector_committable`], fix-2 / codex §9 [P1]);
/// 2. (and 3.) un-strand the rows that enrolment now covers, via
///    [`reenqueue_stranded_vector_rows`] — shared verbatim with the write path's
///    late enrolment.
///
/// # Why it is IDEMPOTENT (R-20-PR: "re-registration is a no-op")
///
/// Every step keys off *state*, not off "was this declaration new": step 1 is
/// `INSERT OR IGNORE`; steps 2-3 act only on rows that are stranded RIGHT NOW.
/// Once the backfill has been drained those rows carry vectors, so a re-apply
/// finds an empty stranded set, returns `false`, and touches neither the
/// terminals nor the cursor. No rewind, no re-embed, no spurious `embedding`
/// window.
///
/// # Not a data migration
///
/// This re-enqueues embed work inside ONE live database at the caller's request.
/// It converts no rows across a version step and introduces no migration (HITL
/// 2026-07-21; cf. TC-46's in-place vec0 reshape).
/// 0.8.20 Slice 22 (R-20-VC / **TC-67**) — the ONE scan of "which node kinds in
/// this corpus are candidates for the dense arm?".
///
/// `row_kind IN ('leaf', 'coverage')` is the `index_targets_for_row_kind` vector
/// -eligibility predicate: `graph` rows are lexically searchable but NEVER
/// embedded, so they are excluded here on a ROW-KIND axis that has nothing to do
/// with the `kind` vocabulary — including them would make TC-67 report structural
/// rows as "unsupported kinds", which is a different (and false) statement.
///
/// Extracted so [`enqueue_declared_vector_backfill`] (which enrols the
/// commit-able half) and [`unsupported_vector_kinds`] (which reports the other
/// half) partition ONE list rather than running two hand-copied queries that
/// could drift — the same TC-56 anti-drift discipline that made
/// [`kind_is_vector_committable`] delegate to [`resolve_source_type`].
///
/// `SELECT DISTINCT … ORDER BY kind` gives the caller a sorted, de-duplicated
/// list for free, which is the reported ordering.
fn vector_eligible_node_kinds(tx: &Connection) -> rusqlite::Result<Vec<String>> {
    let mut stmt = tx.prepare(
        "SELECT DISTINCT kind FROM canonical_nodes
         WHERE row_kind IN ('leaf', 'coverage')
         ORDER BY kind",
    )?;
    let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
    rows.collect::<rusqlite::Result<Vec<String>>>()
}

/// 0.8.20 Slice 22 (R-20-VC / **TC-67**) — **the report that replaces the
/// silence.** The vector-eligible node kinds present in the corpus that
/// [`kind_is_vector_committable`] excludes, i.e. the exact complement of the set
/// [`enqueue_declared_vector_backfill`] enrols.
///
/// Populates [`ProjectionDelta::vector_unsupported_kinds`]. Read that field's
/// doc-comment for the naming, the state-not-diff semantics and the residual;
/// what belongs HERE is the one thing the call SITE decides:
///
/// **It is deliberately NOT gated on `dense_arm_live`.** The enrolment it mirrors
/// is (`apply_projection_config` only calls `enqueue_declared_vector_backfill`
/// with a usable dense runtime, the Q6a graceful-absent path), but this answer does not
/// depend on the session: [`resolve_source_type`]'s vocabulary is a compile-time
/// constant, so "this kind can never be embedded" is equally true with no
/// embedder attached. Gating it would hide the permanent fact behind the
/// transient one, which is the very conflation TC-67 exists to end — a
/// no-embedder caller is exactly the caller who most needs to know that
/// attaching an embedder later will still not embed these kinds.
fn declared_custom_vector_kinds_from(
    registry: &BTreeMap<(PropertyEntityClass, String), StoredProjection>,
) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for stored in registry.values() {
        if stored.wants_vector() {
            if let Some(kinds) = &stored.vector_kinds {
                for kind in kinds {
                    if !vector_storage::kind_is_builtin_vector_committable(kind) {
                        out.insert(kind.clone());
                    }
                }
            }
        }
    }
    out
}

pub(crate) fn unsupported_vector_kinds(tx: &Connection) -> rusqlite::Result<Vec<String>> {
    let registry = load_projection_registry(tx)?;
    let declared_custom = declared_custom_vector_kinds_from(&registry);
    Ok(vector_eligible_node_kinds(tx)?
        .into_iter()
        .filter(|kind| {
            !vector_storage::kind_is_builtin_vector_committable(kind)
                && !declared_custom.contains(kind)
        })
        .collect())
}

fn enqueue_declared_vector_backfill(tx: &Connection) -> rusqlite::Result<bool> {
    if !vector_projection_declared(tx)? {
        return Ok(false);
    }

    let registry = load_projection_registry(tx)?;
    for custom_kind in declared_custom_vector_kinds_from(&registry) {
        register_vector_kind(tx, &custom_kind)?;
    }
    let kinds = vector_eligible_node_kinds(tx)?;
    for kind in kinds.iter().filter(|kind| vector_storage::kind_is_vector_committable_on(tx, kind))
    {
        register_vector_kind(tx, kind)?;
    }

    reenqueue_stranded_vector_rows(tx)
}

/// Enrol and requeue a durable vector declaration during a safe open. The
/// prospective-equivalence guard runs before this function; this function owns
/// the one durable transaction that makes a crash converge to either the old
/// state or a fully queued repair.
pub(crate) fn boot_graft_declared_vector_backfill(
    connection: &Connection,
) -> rusqlite::Result<bool> {
    if !vector_projection_declared(connection)? {
        return Ok(false);
    }
    let tx =
        rusqlite::Transaction::new_unchecked(connection, rusqlite::TransactionBehavior::Immediate)?;
    crate::frozen_read::require_clean_visibility(&tx).map_err(|_| rusqlite::Error::InvalidQuery)?;
    let enqueued = enqueue_declared_vector_backfill(&tx)?;
    tx.commit()?;
    Ok(enqueued)
}

/// 0.8.20 Slice 20c — steps (2) and (3) of the declared-backfill above, as their
/// own function because **both** enrolment doors owe this treatment.
///
/// fix-2 (codex §9 [P2]): [`enqueue_declared_vector_backfill`] is the DECLARE-time
/// door; [`Engine::batch_vector_kinds_needing_enrolment`] selects the WRITE-time
/// enrolment set, and the old write-time path used to
/// enrol a kind while enqueueing only the row in its own batch. A database that
/// persisted a `searchable→vector` declaration while opened WITHOUT an embedder
/// (Q6a graceful-absent: it defers, enrolling nothing), then reopened WITH one and
/// wrote the same kind BEFORE re-applying the projection, therefore drained the new
/// row and reported `ready` while every row from the no-embedder session kept its
/// permanent `'up_to_date'` terminal and no vector. That is a FALSE READY — the
/// exact defect class R-20-DR exists to eliminate — so the two doors share ONE
/// implementation rather than one of them carrying a partial copy.
///
/// Returns `true` iff work was re-enqueued; the caller must then `notify_new_work()`
/// (after its commit — the dispatcher opens its own connection).
///
///   2. find the STRANDED rows — vector-eligible, now vector-kind-registered,
///      carrying an `'up_to_date'` terminal, and carrying NO `_fathomdb_vector_rows`
///      row — and delete their terminals so the scheduler's `terminal IS NULL`
///      predicate sees them again;
///   3. rewind the readiness watermark to just below the lowest stranded cursor, so
///      the scheduler's `write_cursor > cursor` filter reaches them.
///
/// The `_fathomdb_vector_kinds` join is what scopes this to the dense arm: a kind
/// that is not enrolled (including one that is not commit-able, per
/// [`kind_is_vector_committable`]) is not stranded — it has no dense arm to be
/// behind on.
///
/// Idempotent by construction: it acts only on rows that are stranded RIGHT NOW, so
/// once drained the set is empty, it returns `false`, and neither the terminals nor
/// the cursor are touched. A `'failed'` terminal is deliberately NOT re-enqueued
/// (the filter is `'up_to_date'`): re-enqueueing it would loop a permanently-failing
/// row forever, and the documented failure boundary is that a terminally-failed
/// embed stops being outstanding work (see [`derive_dense_readiness`]).
pub(crate) fn reenqueue_stranded_vector_rows(tx: &Connection) -> rusqlite::Result<bool> {
    // (2) The stranded set: covered by the dense arm, terminally marked done, no
    // vector. `MIN` first so a no-op apply costs one indexed probe and stops.
    let lowest_stranded: Option<u64> = tx.query_row(
        "SELECT MIN(n.write_cursor)
         FROM canonical_nodes n
         JOIN _fathomdb_vector_kinds k ON k.kind = n.kind
         JOIN _fathomdb_projection_terminal t ON t.write_cursor = n.write_cursor
         LEFT JOIN _fathomdb_vector_rows v ON v.write_cursor = n.write_cursor
         WHERE n.row_kind IN ('leaf', 'coverage')
           AND t.state = 'up_to_date'
           AND v.write_cursor IS NULL",
        [],
        |row| row.get::<_, Option<u64>>(0),
    )?;
    let Some(lowest_stranded) = lowest_stranded else {
        return Ok(false);
    };

    tx.execute(
        "DELETE FROM _fathomdb_projection_terminal
         WHERE write_cursor IN (
             SELECT n.write_cursor
             FROM canonical_nodes n
             JOIN _fathomdb_vector_kinds k ON k.kind = n.kind
             JOIN _fathomdb_projection_terminal t ON t.write_cursor = n.write_cursor
             LEFT JOIN _fathomdb_vector_rows v ON v.write_cursor = n.write_cursor
             WHERE n.row_kind IN ('leaf', 'coverage')
               AND t.state = 'up_to_date'
               AND v.write_cursor IS NULL
         )",
        [],
    )?;

    // (3) Rewind the readiness watermark just below the lowest stranded row so the
    // scheduler's `write_cursor > cursor` filter reaches it. Never move it
    // FORWARD: rows above the watermark that still hold their terminals are
    // skipped by the scheduler's `terminal IS NULL` predicate, and
    // `advance_projection_cursor` walks the watermark back up over them.
    let rewind_to = lowest_stranded.saturating_sub(1);
    if load_projection_cursor(tx)? > rewind_to {
        store_projection_cursor(tx, rewind_to)?;
    }
    Ok(true)
}

/// 0.8.20 Slice 15d (R-20-PR, Q5) — BOOT re-derive: the engine `ProjectionSpec`
/// is a DERIVED cache, re-driven idempotently on boot. For every persisted
/// registry declaration, clear + backfill its EAV / property-FTS rows from the
/// canonical nodes — so a DB whose registry row survives but whose projection
/// rows are missing/partial (a crash window, a restored registry) CONVERGES on
/// the next open. A no-op (single empty-table read) when no projections are
/// declared — which is every pre-`configure_projections` DB. Runs on the writer
/// connection, single-threaded, before readers spawn.
pub(crate) fn rederive_projections_on_boot(conn: &Connection) -> rusqlite::Result<()> {
    let registry = load_projection_registry(conn)?;
    if registry.is_empty() {
        return Ok(());
    }
    let persisted = persisted_projection_registry_cache_digest(conn)?;
    let expected = expected_projection_registry_cache_digest(conn, &registry)?;
    if persisted == expected {
        return Ok(());
    }
    conn.execute_batch("BEGIN IMMEDIATE")?;
    let result = (|| {
        crate::frozen_read::require_clean_visibility(conn)
            .map_err(|_| rusqlite::Error::InvalidQuery)?;
        for ((entity_class, name), stored) in &registry {
            clear_attribute_projection(conn, *entity_class, name)?;
            backfill_attribute(conn, name, stored)?;
        }
        Ok(())
    })();
    match result {
        Ok(()) => conn.execute_batch("COMMIT"),
        Err(err) => {
            let _ = conn.execute_batch("ROLLBACK");
            Err(err)
        }
    }
}

struct StreamDigest {
    count: u64,
    hasher: Sha256,
    buf: Vec<u8>,
}

impl StreamDigest {
    const FLUSH_THRESHOLD: usize = 4096;

    fn new(domain: &[u8]) -> Self {
        let mut digest = Self {
            count: 0,
            hasher: Sha256::new(),
            buf: Vec::with_capacity(Self::FLUSH_THRESHOLD + 256),
        };
        digest.write_raw(&(domain.len() as u64).to_be_bytes());
        digest.write_raw(domain);
        digest
    }

    #[inline]
    fn write_raw(&mut self, bytes: &[u8]) {
        if self.buf.len() + bytes.len() >= Self::FLUSH_THRESHOLD {
            if !self.buf.is_empty() {
                self.hasher.update(&self.buf);
                self.buf.clear();
            }
            if bytes.len() >= Self::FLUSH_THRESHOLD {
                self.hasher.update(bytes);
                return;
            }
        }
        self.buf.extend_from_slice(bytes);
    }

    #[inline]
    fn update_bytes(&mut self, bytes: &[u8]) {
        self.write_raw(&(bytes.len() as u64).to_be_bytes());
        self.write_raw(bytes);
    }

    #[inline]
    fn update_opt_str(&mut self, value: Option<&str>) {
        match value {
            None => self.write_raw(&[0u8]),
            Some(s) => {
                self.write_raw(&[1u8]);
                self.update_bytes(s.as_bytes());
            }
        }
    }

    #[inline]
    fn update_opt_i64(&mut self, value: Option<i64>) {
        match value {
            None => self.write_raw(&[0u8]),
            Some(v) => {
                self.write_raw(&[1u8]);
                self.write_raw(&v.to_be_bytes());
            }
        }
    }

    #[inline]
    fn update_opt_u64(&mut self, value: Option<u64>) {
        match value {
            None => self.write_raw(&[0u8]),
            Some(v) => {
                self.write_raw(&[1u8]);
                self.write_raw(&v.to_be_bytes());
            }
        }
    }

    fn push_attribute(&mut self, write_cursor: i64, attr_name: &str, attr_value: Option<&str>) {
        self.count = self.count.saturating_add(1);
        self.write_raw(&write_cursor.to_be_bytes());
        self.update_bytes(attr_name.as_bytes());
        self.update_opt_str(attr_value);
    }

    fn push_property_fts(&mut self, write_cursor: i64, attr_name: &str, attr_value: &str) {
        self.count = self.count.saturating_add(1);
        self.write_raw(&write_cursor.to_be_bytes());
        self.update_bytes(attr_name.as_bytes());
        self.update_bytes(attr_value.as_bytes());
    }

    #[allow(clippy::too_many_arguments)]
    fn push_property_value(
        &mut self,
        entity_class: &str,
        write_cursor: i64,
        attr_name: &str,
        value_type: &str,
        text_val: Option<&str>,
        num_int: Option<i64>,
        num_real_bits: Option<u64>,
        bool_val: Option<i64>,
    ) {
        self.count = self.count.saturating_add(1);
        self.update_bytes(entity_class.as_bytes());
        self.write_raw(&write_cursor.to_be_bytes());
        self.update_bytes(attr_name.as_bytes());
        self.update_bytes(value_type.as_bytes());
        self.update_opt_str(text_val);
        self.update_opt_i64(num_int);
        self.update_opt_u64(num_real_bits);
        self.update_opt_i64(bool_val);
    }

    fn push_typed_property_value(
        &mut self,
        entity_class: PropertyEntityClass,
        write_cursor: i64,
        attr_name: &str,
        value: &PropertyValue,
    ) -> rusqlite::Result<()> {
        let class_str = entity_class.as_str();
        match value {
            PropertyValue::String(s) => {
                self.push_property_value(
                    class_str,
                    write_cursor,
                    attr_name,
                    "string",
                    Some(s.as_str()),
                    None,
                    None,
                    None,
                );
            }
            PropertyValue::Int(i) => {
                self.push_property_value(
                    class_str,
                    write_cursor,
                    attr_name,
                    "integer",
                    None,
                    Some(*i),
                    None,
                    None,
                );
            }
            PropertyValue::Float(f) => {
                let norm = crate::properties::normalize_finite_f64(*f)
                    .ok_or(rusqlite::Error::InvalidQuery)?;
                self.push_property_value(
                    class_str,
                    write_cursor,
                    attr_name,
                    "float",
                    None,
                    None,
                    Some(norm.to_bits()),
                    None,
                );
            }
            PropertyValue::Bool(b) => {
                self.push_property_value(
                    class_str,
                    write_cursor,
                    attr_name,
                    "boolean",
                    None,
                    None,
                    None,
                    Some(i64::from(*b)),
                );
            }
        }
        Ok(())
    }

    fn finish(mut self) -> (u64, [u8; 32]) {
        if !self.buf.is_empty() {
            self.hasher.update(&self.buf);
            self.buf.clear();
        }
        (self.count, self.hasher.finalize().into())
    }
}

#[derive(Eq, PartialEq)]
struct ProjectionRegistryCacheDigest {
    attributes: (u64, [u8; 32]),
    property_fts: (u64, [u8; 32]),
    node_property_values: (u64, [u8; 32]),
    edge_property_values: (u64, [u8; 32]),
}

fn expected_projection_registry_cache_digest(
    conn: &Connection,
    registry: &BTreeMap<(PropertyEntityClass, String), StoredProjection>,
) -> rusqlite::Result<ProjectionRegistryCacheDigest> {
    let mut attributes = StreamDigest::new(b"fathomdb:proj-cache:attributes:v1");
    let mut property_fts = StreamDigest::new(b"fathomdb:proj-cache:property_fts:v1");
    let mut node_property_values = StreamDigest::new(b"fathomdb:proj-cache:node_cpv:v1");
    let mut edge_property_values = StreamDigest::new(b"fathomdb:proj-cache:edge_cpv:v1");

    // `registry` is a `BTreeMap` keyed by `(entity_class, name)`, so within each
    // `entity_class` entries are in ascending UTF-8 byte order (`CAST(attr_name AS BLOB)`),
    // so streaming canonical rows ordered by `write_cursor` emits each row class already in
    // canonical `(write_cursor, attr_name)` order with O(1) RAM.
    let node_specs: Vec<(&str, &StoredProjection)> = registry
        .iter()
        .filter(|((entity_class, _), stored)| {
            *entity_class == PropertyEntityClass::Node
                && (stored.wants_eav() || stored.wants_property_value())
        })
        .map(|((_, name), stored)| (name.as_str(), stored))
        .collect();
    if !node_specs.is_empty() {
        let mut statement = conn.prepare(
            "SELECT write_cursor,body,properties FROM canonical_nodes \
             WHERE superseded_at IS NULL AND state='active' ORDER BY write_cursor",
        )?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            let cursor: i64 = row.get(0)?;
            let body = row.get_ref(1)?.as_str()?;
            let properties = crate::properties::decode_properties_row_col(row, 2)?;
            let mut parsed_body = None;
            for &(name, stored) in &node_specs {
                if let Some(typed) = extract_typed_node_property_with_cache(
                    body,
                    properties.as_ref(),
                    name,
                    stored,
                    &mut parsed_body,
                ) {
                    if stored.wants_property_value() {
                        node_property_values.push_typed_property_value(
                            PropertyEntityClass::Node,
                            cursor,
                            name,
                            &typed,
                        )?;
                    }
                    if stored.wants_eav() {
                        let value = property_value_to_eav_cow(&typed);
                        attributes.push_attribute(cursor, name, Some(value.as_ref()));
                        if stored.wants_property_fts() {
                            property_fts.push_property_fts(cursor, name, value.as_ref());
                        }
                    }
                }
            }
        }
    }

    let edge_specs: Vec<&str> = registry
        .iter()
        .filter(|((entity_class, _), stored)| {
            *entity_class == PropertyEntityClass::Edge && stored.wants_property_value()
        })
        .map(|((_, name), _)| name.as_str())
        .collect();
    if !edge_specs.is_empty() {
        let mut statement = conn.prepare(
            "SELECT write_cursor,properties FROM canonical_edges \
             WHERE superseded_at IS NULL AND properties IS NOT NULL ORDER BY write_cursor",
        )?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            let cursor: i64 = row.get(0)?;
            let properties = crate::properties::decode_properties_row_col(row, 1)?;
            if let Some(props) = properties.as_ref() {
                for &name in &edge_specs {
                    if let Some(val) = props.get(name) {
                        edge_property_values.push_typed_property_value(
                            PropertyEntityClass::Edge,
                            cursor,
                            name,
                            val,
                        )?;
                    }
                }
            }
        }
    }

    Ok(ProjectionRegistryCacheDigest {
        attributes: attributes.finish(),
        property_fts: property_fts.finish(),
        node_property_values: node_property_values.finish(),
        edge_property_values: edge_property_values.finish(),
    })
}

fn stream_persisted_cpv_digest(
    conn: &Connection,
    entity_class: &str,
    digest: &mut StreamDigest,
) -> rusqlite::Result<()> {
    // Primary key `(entity_class, write_cursor, attr_name)` with BINARY collation satisfies
    // `ORDER BY write_cursor, attr_name` directly with zero temp B-tree.
    let mut statement = conn.prepare(
        "SELECT write_cursor,attr_name,value_type,text_val,num_val,bool_val \
         FROM canonical_property_values \
         WHERE entity_class=?1 \
         ORDER BY write_cursor,attr_name",
    )?;
    let mut rows = statement.query([entity_class])?;
    while let Some(row) = rows.next()? {
        let write_cursor: i64 = row.get(0)?;
        let attr_name = row.get_ref(1)?.as_str()?;
        let value_type = row.get_ref(2)?.as_str()?;
        let text_val = row.get_ref(3)?.as_str_or_null()?;
        let num_val = row.get_ref(4)?;
        let bool_val: Option<i64> = row.get(5)?;
        let (num_int, num_real_bits) = match (value_type, num_val) {
            ("integer", rusqlite::types::ValueRef::Integer(i)) => (Some(i), None),
            ("float", rusqlite::types::ValueRef::Real(f)) => {
                let norm = crate::properties::normalize_finite_f64(f).unwrap_or(f);
                (None, Some(norm.to_bits()))
            }
            ("float", rusqlite::types::ValueRef::Integer(i)) => {
                let norm = crate::properties::normalize_finite_f64(i as f64).unwrap_or(0.0);
                (None, Some(norm.to_bits()))
            }
            _ => (None, None),
        };
        digest.push_property_value(
            entity_class,
            write_cursor,
            attr_name,
            value_type,
            text_val,
            num_int,
            num_real_bits,
            bool_val,
        );
    }
    Ok(())
}

fn persisted_projection_registry_cache_digest(
    conn: &Connection,
) -> rusqlite::Result<ProjectionRegistryCacheDigest> {
    let mut attributes = StreamDigest::new(b"fathomdb:proj-cache:attributes:v1");
    {
        // Stream via `canonical_attributes_cursor_idx` (`ORDER BY write_cursor`) and sort
        // only the tiny per-cursor group in RAM so SQLite needs no full-table temp B-tree.
        let mut statement = conn.prepare(
            "SELECT write_cursor,attr_name,attr_value FROM canonical_attributes \
             ORDER BY write_cursor",
        )?;
        let mut rows = statement.query([])?;
        let mut current_cursor: Option<i64> = None;
        let mut group: Vec<(String, Option<String>)> = Vec::new();
        let mut pool: Vec<(String, Option<String>)> = Vec::new();
        let flush_group = |cursor: i64,
                           group: &mut Vec<(String, Option<String>)>,
                           pool: &mut Vec<(String, Option<String>)>,
                           digest: &mut StreamDigest| {
            if group.len() > 1 {
                group.sort();
            }
            for (name, value) in group.drain(..) {
                digest.push_attribute(cursor, &name, value.as_deref());
                pool.push((name, value));
            }
        };
        while let Some(row) = rows.next()? {
            let cursor: i64 = row.get(0)?;
            let attr_name_ref = row.get_ref(1)?.as_str()?;
            let attr_value_ref = row.get_ref(2)?.as_str_or_null()?;
            if let Some(prev) = current_cursor {
                if prev != cursor {
                    flush_group(prev, &mut group, &mut pool, &mut attributes);
                    current_cursor = Some(cursor);
                }
            } else {
                current_cursor = Some(cursor);
            }
            let (mut name_buf, mut val_buf) = pool.pop().unwrap_or_else(|| (String::new(), None));
            name_buf.clear();
            name_buf.push_str(attr_name_ref);
            match attr_value_ref {
                Some(v) => {
                    let s = val_buf.get_or_insert_with(String::new);
                    s.clear();
                    s.push_str(v);
                }
                None => {
                    val_buf = None;
                }
            }
            group.push((name_buf, val_buf));
        }
        if let Some(prev) = current_cursor {
            flush_group(prev, &mut group, &mut pool, &mut attributes);
        }
    }

    let mut property_fts = StreamDigest::new(b"fathomdb:proj-cache:property_fts:v1");
    {
        let mut statement = conn.prepare(
            "SELECT write_cursor,attr_name,attr_value FROM property_search_index \
             ORDER BY write_cursor,CAST(attr_name AS BLOB),CAST(attr_value AS BLOB)",
        )?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            let write_cursor: i64 = row.get(0)?;
            let attr_name = row.get_ref(1)?.as_str()?;
            let attr_value = row.get_ref(2)?.as_str()?;
            property_fts.push_property_fts(write_cursor, attr_name, attr_value);
        }
    }

    let mut node_property_values = StreamDigest::new(b"fathomdb:proj-cache:node_cpv:v1");
    stream_persisted_cpv_digest(conn, "node", &mut node_property_values)?;

    let mut edge_property_values = StreamDigest::new(b"fathomdb:proj-cache:edge_cpv:v1");
    stream_persisted_cpv_digest(conn, "edge", &mut edge_property_values)?;

    Ok(ProjectionRegistryCacheDigest {
        attributes: attributes.finish(),
        property_fts: property_fts.finish(),
        node_property_values: node_property_values.finish(),
        edge_property_values: edge_property_values.finish(),
    })
}

impl Engine {
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn configure_vector_kind_for_test(&self, kind: &str) -> Result<(), EngineError> {
        let _operation = self.ensure_open()?;
        let mut connection = self.connection.lock().map_err(|_| EngineError::Storage)?;
        let connection = connection.as_mut().ok_or(EngineError::Closing)?;
        connection
            .execute(
                "INSERT OR REPLACE INTO _fathomdb_vector_kinds(kind, profile, created_at)
                 VALUES(?1, ?2, 0)",
                params![kind, DEFAULT_VECTOR_PROFILE],
            )
            .map_err(|_| EngineError::Storage)?;
        Ok(())
    }

    /// Install the pre-Slice-23 inert vector-subobject shape for compatibility tests.
    ///
    /// The mutation and a matching projection-generation transition are atomic,
    /// so tests can exercise legacy reconciliation without manufacturing the
    /// declaration-digest corruption that Slice 40 must reject.
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn set_legacy_projection_vector_declared_for_test(
        &self,
        name: &str,
    ) -> Result<(), EngineError> {
        let _operation = self.ensure_open()?;
        let mut connection = self.connection.lock().map_err(|_| EngineError::Storage)?;
        let connection = connection.as_mut().ok_or(EngineError::Closing)?;
        let tx = connection
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|_| EngineError::Storage)?;
        crate::frozen_read::require_clean_visibility(&tx)?;
        let changed = tx
            .execute(
                "UPDATE _fathomdb_projection_registry SET vector_declared = 1 \
                 WHERE entity_class = 'node' AND name = ?1",
                [name],
            )
            .map_err(|_| EngineError::Storage)?;
        if changed != 1 {
            return Err(EngineError::Storage);
        }
        projection_generation::transition(&tx, ProjectionGenerationOriginV1::Configuration)?;
        tx.commit().map_err(|_| EngineError::Storage)
    }

    /// Install the inert pre-Slice-23 FTS/vector subobject shape for tests.
    ///
    /// The named row must already be a plain filterable declaration. The
    /// registry mutation and matching generation transition are atomic, so the
    /// fixture exercises inert-shape handling without bypassing current
    /// projection-generation authority.
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn set_legacy_projection_search_subobjects_for_test(
        &self,
        name: &str,
    ) -> Result<(), EngineError> {
        let _operation = self.ensure_open()?;
        let mut connection = self.connection.lock().map_err(|_| EngineError::Storage)?;
        let connection = connection.as_mut().ok_or(EngineError::Closing)?;
        let tx = connection
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|_| EngineError::Storage)?;
        crate::frozen_read::require_clean_visibility(&tx)?;
        let changed = tx
            .execute(
                "UPDATE _fathomdb_projection_registry \
                 SET fts_tokenizer='', vector_declared=1 \
                 WHERE entity_class='node' AND name=?1 AND roles='filterable' \
                   AND fts_tokenizer IS NULL AND vector_declared=0",
                [name],
            )
            .map_err(|_| EngineError::Storage)?;
        if changed != 1 {
            return Err(EngineError::Storage);
        }
        projection_generation::transition(&tx, ProjectionGenerationOriginV1::Configuration)?;
        tx.commit().map_err(|_| EngineError::Storage)
    }
}

#[cfg(test)]
mod span_erasure_tests {
    use super::*;

    #[test]
    fn row_erasure_removes_orphan_span_without_mapping_trigger() {
        crate::configure_runtime_for_open().unwrap();
        crate::register_sqlite_vec_extension();
        let mut connection = Connection::open_in_memory().unwrap();
        fathomdb_schema::migrate(&connection).unwrap();
        ensure_vector_partition(&connection, 8).unwrap();
        connection
            .execute("INSERT INTO _fathomdb_vector_spans VALUES(42,42,0,0,NULL,0)", [])
            .unwrap();
        let tx = connection.transaction().unwrap();
        erase_row_projections(&tx, 42).unwrap();
        assert_eq!(
            tx.query_row("SELECT COUNT(*) FROM _fathomdb_vector_spans", [], |row| row
                .get::<_, u64>(0))
                .unwrap(),
            0
        );
    }
}

/// Requeue legacy edge skips and restore derived lexical history atomically.
pub(crate) fn reconcile_edge_history_on_boot(connection: &Connection) -> rusqlite::Result<bool> {
    connection.execute_batch("BEGIN IMMEDIATE")?;
    let result = (|| {
        crate::frozen_read::require_clean_visibility(connection)
            .map_err(|_| rusqlite::Error::InvalidQuery)?;
        let now = crate::current_epoch_seconds();
        let rows = {
            let mut stmt = connection.prepare(
                "SELECT e.write_cursor,e.kind,e.body,e.superseded_at,e.t_invalid,pt.state
                 FROM canonical_edges e
                 LEFT JOIN _fathomdb_projection_terminal pt ON pt.write_cursor=e.write_cursor
                 WHERE e.body IS NOT NULL AND (e.superseded_at IS NOT NULL OR e.t_invalid<=?1)",
            )?;
            let collected = stmt
                .query_map([now], |r| {
                    Ok((
                        r.get::<_, u64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, Option<i64>>(3)?,
                        r.get::<_, Option<i64>>(4)?,
                        r.get::<_, Option<String>>(5)?,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            collected
        };
        let lexical_cursors: std::collections::HashSet<u64> = if rows.is_empty() {
            std::collections::HashSet::new()
        } else {
            let mut stmt = connection.prepare("SELECT write_cursor FROM search_index_edges")?;
            let cursors = stmt.query_map([], |row| row.get(0))?;
            cursors.collect::<rusqlite::Result<_>>()?
        };
        let mut rewind = None;
        let mut lexical_restored = false;
        for (cursor, kind, body, _, _, terminal) in rows {
            if !crate::dependency_closure::projection_owner_is_eligible_at(connection, cursor, now)
                .map_err(|_| rusqlite::Error::InvalidQuery)?
            {
                continue;
            }
            if !lexical_cursors.contains(&cursor) {
                physical_erasure::mark_dirty(connection)?;
                connection.execute(
                    "INSERT INTO search_index_edges(body,kind,write_cursor) VALUES(?1,?2,?3)",
                    params![body, kind, cursor],
                )?;
                lexical_restored = true;
            }
            if terminal.as_deref() == Some("up_to_date")
                && crate::projection_commit::projection_physical_tuple_is_empty(connection, cursor)?
            {
                connection.execute(
                    "DELETE FROM _fathomdb_projection_terminal WHERE write_cursor=?1",
                    [cursor],
                )?;
                rewind = Some(rewind.map_or(cursor, |old: u64| old.min(cursor)));
            } else {
                crate::projection_generation::member_completion(
                    connection,
                    cursor,
                    "edge_fact",
                    true,
                    crate::ProjectionRuntimeStateV1::Usable,
                )
                .map_err(|_| rusqlite::Error::InvalidQuery)?;
            }
        }
        if lexical_restored {
            crate::write_commit::bump_global_struct(connection)?;
        }
        if let Some(cursor) = rewind {
            let below = cursor.saturating_sub(1);
            if load_projection_cursor(connection)? > below {
                store_projection_cursor(connection, below)?;
            }
        }
        Ok(rewind.is_some())
    })();
    match result {
        Ok(changed) => {
            connection.execute_batch("COMMIT")?;
            Ok(changed)
        }
        Err(error) => {
            let _ = connection.execute_batch("ROLLBACK");
            Err(error)
        }
    }
}

#[cfg(test)]
mod historical_reconciliation_tests {
    use super::*;

    fn reconciliation_steps(count: usize) -> u64 {
        let dir = tempfile::TempDir::new().unwrap();
        let opened =
            Engine::open_without_embedder_for_test(dir.path().join("history.sqlite")).unwrap();
        let source = SourceId::new("test:history-scaling").unwrap();
        let mut writes = vec![];
        for id in ["a", "b"] {
            writes.push(PreparedWrite::Node {
                kind: "doc".into(),
                body: id.into(),
                logical_id: Some(id.into()),
                source_id: source.clone(),
                state: InitialState::Active,
                reason: None,
                valid_from: None,
                valid_until: None,
                properties: None,
            });
        }
        for i in 0..count {
            writes.push(PreparedWrite::Edge {
                kind: "link".into(),
                from: "a".into(),
                to: "b".into(),
                source_id: source.clone(),
                logical_id: Some(format!("edge{i}")),
                body: Some(format!("history{i}")),
                t_valid: None,
                t_invalid: None,
                confidence: None,
                extractor_model_id: None,
                temporal_fallback: None,
                properties: None,
            });
        }
        opened.engine.write(&writes).unwrap();
        let counter = Arc::new(AtomicU64::new(0));
        let observed = counter.clone();
        let mut guard = opened.engine.connection.lock().unwrap();
        let conn = guard.as_mut().unwrap();
        conn.progress_handler(
            1,
            Some(move || {
                observed.fetch_add(1, Ordering::Relaxed);
                false
            }),
        )
        .unwrap();
        reconcile_edge_history_on_boot(conn).unwrap();
        conn.progress_handler(0, Option::<fn() -> bool>::None).unwrap();
        let steps = counter.load(Ordering::Relaxed);
        drop(guard);
        opened.engine.close().unwrap();
        steps
    }

    #[test]
    fn historical_boot_reconciliation_scales_linearly() {
        let small = reconciliation_steps(64);
        let large = reconciliation_steps(256);
        eprintln!(
            "historical reconciliation VM steps: 64={small}, 256={large}, ratio={:.3}",
            large as f64 / small as f64
        );
        assert!(
            large < small * 6,
            "four times the history must not approach quadratic reconciliation work"
        );
    }
}
