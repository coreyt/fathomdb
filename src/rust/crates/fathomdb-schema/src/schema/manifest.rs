/// Coarse export/audit classification for every Schema-39 table and shadow.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum TableExportClass {
    /// Canonical, operational, provenance, and schema declaration authority.
    DurableAuthority,
    /// Opt-in actuation receipts and dependency closure audit records.
    OptInAudit,
    /// Opt-in dense vector index and embedder metadata tables.
    OptInVector,
    /// Recomputable lexical, attribute, and typed-property projections.
    DerivedProjection,
    /// Internal runtime watermarks, migration history, and virtual-table shadows.
    InternalRuntime,
}

/// Visibility trigger classification for Schema 39+ partitioned frozen reads (`ADR #103`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VisibilityTriggerClass {
    /// Class 1A: `canonical_nodes` (`scope`, `kind`, `write_cursor`).
    ScopedCanonicalNode,
    /// Class 1B: `canonical_edges` (`scope`, `kind`, `write_cursor`).
    ScopedCanonicalEdge,
    /// Class 1C: provenance tables (`_fathomdb_artifact_revisions`, `_fathomdb_source_versions`, `_fathomdb_source_links`).
    ScopedProvenance,
    /// Class 1D: dependency tables (`_fathomdb_source_dependencies`, `_fathomdb_dependency_closures`).
    ScopedDependency,
    /// Class 1E: `operational_state` (`scope`, `write_cursor`, never bumps `scope_destructive`).
    ScopedOperationalState,
    /// Class 2 (row-owned) & Class 3 (global metadata): raw SQL bumps `global_struct`.
    GlobalStruct,
}

/// Single-source metadata declaration for every Schema-39 named table.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TableManifestEntry {
    pub name: &'static str,
    pub is_canonical: bool,
    pub visibility_trigger_prefix: Option<&'static str>,
    pub visibility_trigger_min_version: Option<u32>,
    pub visibility_trigger_class: Option<VisibilityTriggerClass>,
    pub row_owned_cursor_column: Option<&'static str>,
    pub has_non_projection_write_cursor: bool,
    pub export_class: TableExportClass,
    pub guard_canonical_custom_triggers: bool,
    pub guard_projection_custom_triggers: bool,
    pub physical_erasure_metadata: bool,
}

/// FTS5 shadow-table suffixes materialized alongside virtual FTS tables.
pub const FTS5_SHADOW_SUFFIXES: &[&str] = &["_config", "_content", "_data", "_docsize", "_idx"];

/// Named shadow suffixes materialized alongside the `vector_default` `vec0` partition.
pub const VEC0_NAMED_SHADOW_SUFFIXES: &[&str] = &["chunks", "info", "rowids", "auxiliary"];

/// Numbered shadow prefixes materialized per chunk/column alongside `vector_default`.
pub const VEC0_NUMBERED_SHADOW_PREFIXES: &[&str] =
    &["vector_chunks", "metadatachunks", "metadatatext"];

/// Built-in non-visibility triggers that FathomDB creates natively on `sqlite_master`.
pub const BUILTIN_NON_VISIBILITY_TRIGGERS: &[&str] = &[
    "_fathomdb_vector_spans_mapping_delete",
    "_fathomdb_projection_generation_immutable",
    "_fathomdb_projection_generation_retain",
    "_fathomdb_actuation_ref_owner_before_insert",
];

const FTS5_VIRTUAL_TABLES: &[&str] =
    &["search_index", "search_index_v2", "search_index_edges", "property_search_index"];

/// Returns `true` when `name` is a SQLite FTS5 shadow table for any FathomDB FTS index.
#[must_use]
pub fn is_fts5_shadow_table(name: &str) -> bool {
    for base in FTS5_VIRTUAL_TABLES {
        if let Some(suffix) = name.strip_prefix(base) {
            if FTS5_SHADOW_SUFFIXES.contains(&suffix) {
                return true;
            }
        }
    }
    false
}

/// Returns `true` when `name` is a `sqlite-vec` shadow table for `vector_default`.
#[must_use]
pub fn is_vec0_shadow_table(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("vector_default_") else {
        return false;
    };
    if VEC0_NAMED_SHADOW_SUFFIXES.contains(&rest) {
        return true;
    }
    for prefix in VEC0_NUMBERED_SHADOW_PREFIXES {
        if let Some(digits) = rest.strip_prefix(prefix) {
            if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
                return true;
            }
        }
    }
    false
}

/// Single authoritative Schema-39 manifest covering all 36 named tables
/// (31 regular tables + 5 FTS5/vec0 virtual tables).
///
/// Canonical tables appear first in stable display order for [`CANONICAL_TABLES`],
/// and visibility-trigger entries preserve the schema-version progression
/// order (`31 -> 32 -> 33 -> 35 -> 38`).
pub const TABLE_MANIFEST: &[TableManifestEntry] = &[
    // --- Canonical tables (lead in stable display order) ---
    TableManifestEntry {
        name: "canonical_nodes",
        is_canonical: true,
        visibility_trigger_prefix: Some("cn"),
        visibility_trigger_min_version: Some(31),
        visibility_trigger_class: Some(VisibilityTriggerClass::ScopedCanonicalNode),
        row_owned_cursor_column: None,
        has_non_projection_write_cursor: true,
        export_class: TableExportClass::DurableAuthority,
        guard_canonical_custom_triggers: true,
        guard_projection_custom_triggers: true,
        physical_erasure_metadata: false,
    },
    TableManifestEntry {
        name: "canonical_edges",
        is_canonical: true,
        visibility_trigger_prefix: Some("ce"),
        visibility_trigger_min_version: Some(31),
        visibility_trigger_class: Some(VisibilityTriggerClass::ScopedCanonicalEdge),
        row_owned_cursor_column: None,
        has_non_projection_write_cursor: true,
        export_class: TableExportClass::DurableAuthority,
        guard_canonical_custom_triggers: true,
        guard_projection_custom_triggers: true,
        physical_erasure_metadata: false,
    },
    TableManifestEntry {
        name: "operational_collections",
        is_canonical: true,
        visibility_trigger_prefix: Some("oc"),
        visibility_trigger_min_version: Some(33),
        visibility_trigger_class: Some(VisibilityTriggerClass::GlobalStruct),
        row_owned_cursor_column: None,
        has_non_projection_write_cursor: false,
        export_class: TableExportClass::DurableAuthority,
        guard_canonical_custom_triggers: true,
        guard_projection_custom_triggers: true,
        physical_erasure_metadata: false,
    },
    TableManifestEntry {
        name: "operational_mutations",
        is_canonical: true,
        visibility_trigger_prefix: None,
        visibility_trigger_min_version: None,
        visibility_trigger_class: None,
        row_owned_cursor_column: None,
        has_non_projection_write_cursor: true,
        export_class: TableExportClass::DurableAuthority,
        guard_canonical_custom_triggers: true,
        guard_projection_custom_triggers: true,
        physical_erasure_metadata: true,
    },
    TableManifestEntry {
        name: "operational_state",
        is_canonical: true,
        visibility_trigger_prefix: Some("os"),
        visibility_trigger_min_version: Some(33),
        visibility_trigger_class: Some(VisibilityTriggerClass::ScopedOperationalState),
        row_owned_cursor_column: None,
        has_non_projection_write_cursor: true,
        export_class: TableExportClass::DurableAuthority,
        guard_canonical_custom_triggers: true,
        guard_projection_custom_triggers: true,
        physical_erasure_metadata: true,
    },
    // --- Provenance, registry, timestamps (DurableAuthority) ---
    TableManifestEntry {
        name: "_fathomdb_artifact_revisions",
        is_canonical: false,
        visibility_trigger_prefix: Some("ar"),
        visibility_trigger_min_version: Some(31),
        visibility_trigger_class: Some(VisibilityTriggerClass::ScopedProvenance),
        row_owned_cursor_column: None,
        has_non_projection_write_cursor: true,
        export_class: TableExportClass::DurableAuthority,
        guard_canonical_custom_triggers: true,
        guard_projection_custom_triggers: true,
        physical_erasure_metadata: true,
    },
    TableManifestEntry {
        name: "_fathomdb_source_versions",
        is_canonical: false,
        visibility_trigger_prefix: Some("sv"),
        visibility_trigger_min_version: Some(31),
        visibility_trigger_class: Some(VisibilityTriggerClass::ScopedProvenance),
        row_owned_cursor_column: None,
        has_non_projection_write_cursor: false,
        export_class: TableExportClass::DurableAuthority,
        guard_canonical_custom_triggers: true,
        guard_projection_custom_triggers: true,
        physical_erasure_metadata: true,
    },
    TableManifestEntry {
        name: "_fathomdb_source_links",
        is_canonical: false,
        visibility_trigger_prefix: Some("sl"),
        visibility_trigger_min_version: Some(31),
        visibility_trigger_class: Some(VisibilityTriggerClass::ScopedProvenance),
        row_owned_cursor_column: None,
        has_non_projection_write_cursor: false,
        export_class: TableExportClass::DurableAuthority,
        guard_canonical_custom_triggers: true,
        guard_projection_custom_triggers: true,
        physical_erasure_metadata: true,
    },
    TableManifestEntry {
        name: "_fathomdb_source_dependencies",
        is_canonical: false,
        visibility_trigger_prefix: Some("sd"),
        visibility_trigger_min_version: Some(31),
        visibility_trigger_class: Some(VisibilityTriggerClass::ScopedDependency),
        row_owned_cursor_column: None,
        has_non_projection_write_cursor: false,
        export_class: TableExportClass::DurableAuthority,
        guard_canonical_custom_triggers: true,
        guard_projection_custom_triggers: true,
        physical_erasure_metadata: true,
    },
    TableManifestEntry {
        name: "_fathomdb_projection_registry",
        is_canonical: false,
        visibility_trigger_prefix: Some("pr"),
        visibility_trigger_min_version: Some(31),
        visibility_trigger_class: Some(VisibilityTriggerClass::GlobalStruct),
        row_owned_cursor_column: None,
        has_non_projection_write_cursor: false,
        export_class: TableExportClass::DurableAuthority,
        guard_canonical_custom_triggers: true,
        guard_projection_custom_triggers: true,
        physical_erasure_metadata: false,
    },
    TableManifestEntry {
        name: "_fathomdb_vector_kinds",
        is_canonical: false,
        visibility_trigger_prefix: Some("vk"),
        visibility_trigger_min_version: Some(31),
        visibility_trigger_class: Some(VisibilityTriggerClass::GlobalStruct),
        row_owned_cursor_column: None,
        has_non_projection_write_cursor: false,
        export_class: TableExportClass::DurableAuthority,
        guard_canonical_custom_triggers: true,
        guard_projection_custom_triggers: true,
        physical_erasure_metadata: false,
    },
    TableManifestEntry {
        name: "_fathomdb_commit_timestamps",
        is_canonical: false,
        visibility_trigger_prefix: None,
        visibility_trigger_min_version: None,
        visibility_trigger_class: None,
        row_owned_cursor_column: None,
        has_non_projection_write_cursor: true,
        export_class: TableExportClass::DurableAuthority,
        guard_canonical_custom_triggers: true,
        guard_projection_custom_triggers: true,
        physical_erasure_metadata: false,
    },
    // --- Audit tables (OptInAudit) ---
    TableManifestEntry {
        name: "_fathomdb_actuation_receipts",
        is_canonical: false,
        visibility_trigger_prefix: None,
        visibility_trigger_min_version: None,
        visibility_trigger_class: None,
        row_owned_cursor_column: None,
        has_non_projection_write_cursor: false,
        export_class: TableExportClass::OptInAudit,
        guard_canonical_custom_triggers: true,
        guard_projection_custom_triggers: true,
        physical_erasure_metadata: true,
    },
    TableManifestEntry {
        name: "_fathomdb_actuation_receipt_source_refs",
        is_canonical: false,
        visibility_trigger_prefix: None,
        visibility_trigger_min_version: None,
        visibility_trigger_class: None,
        row_owned_cursor_column: None,
        has_non_projection_write_cursor: false,
        export_class: TableExportClass::OptInAudit,
        guard_canonical_custom_triggers: true,
        guard_projection_custom_triggers: true,
        physical_erasure_metadata: true,
    },
    TableManifestEntry {
        name: "_fathomdb_dependency_closures",
        is_canonical: false,
        visibility_trigger_prefix: Some("dc"),
        visibility_trigger_min_version: Some(31),
        visibility_trigger_class: Some(VisibilityTriggerClass::ScopedDependency),
        row_owned_cursor_column: None,
        has_non_projection_write_cursor: false,
        export_class: TableExportClass::OptInAudit,
        guard_canonical_custom_triggers: true,
        guard_projection_custom_triggers: true,
        physical_erasure_metadata: true,
    },
    // --- Vector partition and metadata (OptInVector) ---
    TableManifestEntry {
        name: "vector_default",
        is_canonical: false,
        visibility_trigger_prefix: None,
        visibility_trigger_min_version: None,
        visibility_trigger_class: None,
        row_owned_cursor_column: Some("rowid"),
        has_non_projection_write_cursor: false,
        export_class: TableExportClass::OptInVector,
        guard_canonical_custom_triggers: false,
        guard_projection_custom_triggers: true,
        physical_erasure_metadata: false,
    },
    TableManifestEntry {
        name: "_fathomdb_vector_rows",
        is_canonical: false,
        visibility_trigger_prefix: Some("vr"),
        visibility_trigger_min_version: Some(31),
        visibility_trigger_class: Some(VisibilityTriggerClass::GlobalStruct),
        row_owned_cursor_column: Some("write_cursor"),
        has_non_projection_write_cursor: false,
        export_class: TableExportClass::OptInVector,
        guard_canonical_custom_triggers: true,
        guard_projection_custom_triggers: true,
        physical_erasure_metadata: false,
    },
    TableManifestEntry {
        name: "_fathomdb_vector_spans",
        is_canonical: false,
        visibility_trigger_prefix: Some("vs"),
        visibility_trigger_min_version: Some(35),
        visibility_trigger_class: Some(VisibilityTriggerClass::GlobalStruct),
        row_owned_cursor_column: Some("write_cursor"),
        has_non_projection_write_cursor: false,
        export_class: TableExportClass::OptInVector,
        guard_canonical_custom_triggers: true,
        guard_projection_custom_triggers: true,
        physical_erasure_metadata: false,
    },
    TableManifestEntry {
        name: "_fathomdb_embedder_profiles",
        is_canonical: false,
        visibility_trigger_prefix: Some("ep"),
        visibility_trigger_min_version: Some(31),
        visibility_trigger_class: Some(VisibilityTriggerClass::GlobalStruct),
        row_owned_cursor_column: None,
        has_non_projection_write_cursor: false,
        export_class: TableExportClass::OptInVector,
        guard_canonical_custom_triggers: true,
        guard_projection_custom_triggers: true,
        physical_erasure_metadata: false,
    },
    TableManifestEntry {
        name: "_fathomdb_embed_probe",
        is_canonical: false,
        visibility_trigger_prefix: None,
        visibility_trigger_min_version: None,
        visibility_trigger_class: None,
        row_owned_cursor_column: None,
        has_non_projection_write_cursor: false,
        export_class: TableExportClass::OptInVector,
        guard_canonical_custom_triggers: true,
        guard_projection_custom_triggers: true,
        physical_erasure_metadata: false,
    },
    // --- Derived projections (DerivedProjection) ---
    TableManifestEntry {
        name: "canonical_attributes",
        is_canonical: false,
        visibility_trigger_prefix: Some("ca"),
        visibility_trigger_min_version: Some(31),
        visibility_trigger_class: Some(VisibilityTriggerClass::GlobalStruct),
        row_owned_cursor_column: Some("write_cursor"),
        has_non_projection_write_cursor: false,
        export_class: TableExportClass::DerivedProjection,
        guard_canonical_custom_triggers: true,
        guard_projection_custom_triggers: true,
        physical_erasure_metadata: false,
    },
    TableManifestEntry {
        name: "canonical_property_values",
        is_canonical: false,
        visibility_trigger_prefix: Some("cpv"),
        visibility_trigger_min_version: Some(38),
        visibility_trigger_class: Some(VisibilityTriggerClass::GlobalStruct),
        row_owned_cursor_column: Some("write_cursor"),
        has_non_projection_write_cursor: false,
        export_class: TableExportClass::DerivedProjection,
        guard_canonical_custom_triggers: true,
        guard_projection_custom_triggers: true,
        physical_erasure_metadata: false,
    },
    TableManifestEntry {
        name: "search_index",
        is_canonical: false,
        visibility_trigger_prefix: None,
        visibility_trigger_min_version: None,
        visibility_trigger_class: None,
        row_owned_cursor_column: Some("write_cursor"),
        has_non_projection_write_cursor: false,
        export_class: TableExportClass::DerivedProjection,
        guard_canonical_custom_triggers: false,
        guard_projection_custom_triggers: false,
        physical_erasure_metadata: false,
    },
    TableManifestEntry {
        name: "search_index_v2",
        is_canonical: false,
        visibility_trigger_prefix: None,
        visibility_trigger_min_version: None,
        visibility_trigger_class: None,
        row_owned_cursor_column: Some("write_cursor"),
        has_non_projection_write_cursor: false,
        export_class: TableExportClass::DerivedProjection,
        guard_canonical_custom_triggers: false,
        guard_projection_custom_triggers: false,
        physical_erasure_metadata: false,
    },
    TableManifestEntry {
        name: "search_index_edges",
        is_canonical: false,
        visibility_trigger_prefix: None,
        visibility_trigger_min_version: None,
        visibility_trigger_class: None,
        row_owned_cursor_column: Some("write_cursor"),
        has_non_projection_write_cursor: false,
        export_class: TableExportClass::DerivedProjection,
        guard_canonical_custom_triggers: false,
        guard_projection_custom_triggers: false,
        physical_erasure_metadata: false,
    },
    TableManifestEntry {
        name: "property_search_index",
        is_canonical: false,
        visibility_trigger_prefix: None,
        visibility_trigger_min_version: None,
        visibility_trigger_class: None,
        row_owned_cursor_column: Some("write_cursor"),
        has_non_projection_write_cursor: false,
        export_class: TableExportClass::DerivedProjection,
        guard_canonical_custom_triggers: false,
        guard_projection_custom_triggers: false,
        physical_erasure_metadata: false,
    },
    // --- Internal runtime tables (InternalRuntime) ---
    TableManifestEntry {
        name: "_fathomdb_projection_state",
        is_canonical: false,
        visibility_trigger_prefix: Some("ps"),
        visibility_trigger_min_version: Some(31),
        visibility_trigger_class: Some(VisibilityTriggerClass::GlobalStruct),
        row_owned_cursor_column: None,
        has_non_projection_write_cursor: false,
        export_class: TableExportClass::InternalRuntime,
        guard_canonical_custom_triggers: true,
        guard_projection_custom_triggers: true,
        physical_erasure_metadata: false,
    },
    TableManifestEntry {
        name: "_fathomdb_projection_terminal",
        is_canonical: false,
        visibility_trigger_prefix: Some("pt"),
        visibility_trigger_min_version: Some(31),
        visibility_trigger_class: Some(VisibilityTriggerClass::GlobalStruct),
        row_owned_cursor_column: Some("write_cursor"),
        has_non_projection_write_cursor: false,
        export_class: TableExportClass::InternalRuntime,
        guard_canonical_custom_triggers: true,
        guard_projection_custom_triggers: true,
        physical_erasure_metadata: false,
    },
    TableManifestEntry {
        name: "_fathomdb_projection_generations",
        is_canonical: false,
        visibility_trigger_prefix: Some("pg"),
        visibility_trigger_min_version: Some(32),
        visibility_trigger_class: Some(VisibilityTriggerClass::GlobalStruct),
        row_owned_cursor_column: None,
        has_non_projection_write_cursor: false,
        export_class: TableExportClass::InternalRuntime,
        guard_canonical_custom_triggers: true,
        guard_projection_custom_triggers: true,
        physical_erasure_metadata: false,
    },
    TableManifestEntry {
        name: "_fathomdb_projection_generation_current",
        is_canonical: false,
        visibility_trigger_prefix: Some("pc"),
        visibility_trigger_min_version: Some(32),
        visibility_trigger_class: Some(VisibilityTriggerClass::GlobalStruct),
        row_owned_cursor_column: None,
        has_non_projection_write_cursor: false,
        export_class: TableExportClass::InternalRuntime,
        guard_canonical_custom_triggers: true,
        guard_projection_custom_triggers: true,
        physical_erasure_metadata: false,
    },
    TableManifestEntry {
        name: "_fathomdb_schema_migrations",
        is_canonical: false,
        visibility_trigger_prefix: None,
        visibility_trigger_min_version: None,
        visibility_trigger_class: None,
        row_owned_cursor_column: None,
        has_non_projection_write_cursor: false,
        export_class: TableExportClass::InternalRuntime,
        guard_canonical_custom_triggers: true,
        guard_projection_custom_triggers: true,
        physical_erasure_metadata: false,
    },
    TableManifestEntry {
        name: "_fathomdb_schema_meta",
        is_canonical: false,
        visibility_trigger_prefix: None,
        visibility_trigger_min_version: None,
        visibility_trigger_class: None,
        row_owned_cursor_column: None,
        has_non_projection_write_cursor: false,
        export_class: TableExportClass::InternalRuntime,
        guard_canonical_custom_triggers: true,
        guard_projection_custom_triggers: true,
        physical_erasure_metadata: false,
    },
    TableManifestEntry {
        name: "_fathomdb_open_state",
        is_canonical: false,
        visibility_trigger_prefix: None,
        visibility_trigger_min_version: None,
        visibility_trigger_class: None,
        row_owned_cursor_column: None,
        has_non_projection_write_cursor: false,
        export_class: TableExportClass::InternalRuntime,
        guard_canonical_custom_triggers: true,
        guard_projection_custom_triggers: true,
        physical_erasure_metadata: false,
    },
    TableManifestEntry {
        name: "_fathomdb_read_visibility_state",
        is_canonical: false,
        visibility_trigger_prefix: None,
        visibility_trigger_min_version: None,
        visibility_trigger_class: None,
        row_owned_cursor_column: None,
        has_non_projection_write_cursor: false,
        export_class: TableExportClass::InternalRuntime,
        guard_canonical_custom_triggers: true,
        guard_projection_custom_triggers: true,
        physical_erasure_metadata: false,
    },
    TableManifestEntry {
        name: "_fathomdb_erasure_requests",
        is_canonical: false,
        visibility_trigger_prefix: None,
        visibility_trigger_min_version: None,
        visibility_trigger_class: None,
        row_owned_cursor_column: None,
        has_non_projection_write_cursor: false,
        export_class: TableExportClass::InternalRuntime,
        guard_canonical_custom_triggers: true,
        guard_projection_custom_triggers: true,
        physical_erasure_metadata: false,
    },
    TableManifestEntry {
        name: "_fathomdb_scope_visibility_watermarks",
        is_canonical: false,
        visibility_trigger_prefix: None,
        visibility_trigger_min_version: None,
        visibility_trigger_class: None,
        row_owned_cursor_column: None,
        has_non_projection_write_cursor: false,
        export_class: TableExportClass::InternalRuntime,
        guard_canonical_custom_triggers: true,
        guard_projection_custom_triggers: true,
        physical_erasure_metadata: false,
    },
];

const CANONICAL_TABLE_COUNT: usize = {
    let mut count = 0;
    let mut i = 0;
    while i < TABLE_MANIFEST.len() {
        if TABLE_MANIFEST[i].is_canonical {
            count += 1;
        }
        i += 1;
    }
    count
};

const CANONICAL_TABLES_STORAGE: [&str; CANONICAL_TABLE_COUNT] = {
    let mut out = [""; CANONICAL_TABLE_COUNT];
    let mut src = 0;
    let mut dst = 0;
    while src < TABLE_MANIFEST.len() {
        if TABLE_MANIFEST[src].is_canonical {
            out[dst] = TABLE_MANIFEST[src].name;
            dst += 1;
        }
        src += 1;
    }
    out
};

/// Canonical tables owned by the rewrite-era schema, in stable display
/// order, derived directly from [`TABLE_MANIFEST`]. Excludes FTS, vec0,
/// and projection shadow tables (re-derivable from canonical state) and
/// internal `_fathomdb_*` metadata.
///
/// `doctor dump-row-counts` enumerates this set; `doctor dump-schema`
/// uses it to order canonical tables ahead of derived/internal ones.
pub const CANONICAL_TABLES: &[&str] = &CANONICAL_TABLES_STORAGE;
