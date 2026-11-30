//! Option structs standing in for the Python keyword / TypeScript options
//! arguments. Each `Default` equals the documented Python/TypeScript defaults.

use std::path::PathBuf;

use fathomdb_engine::{
    EngineConfig, Filter, GraphSeedMode, Predicate, PropertyPredicate, ReadView, ScopePolicy,
    SearchFilter, SnippetOptions, SyncMode, TraversalDirection, DEFAULT_GRAPH_SEED_K,
};

use crate::error::Result;
use crate::guard;

/// `Engine::open` options: `config`, `use_default_embedder` (default `false`),
/// `create_if_missing` (default `true`), `migrate` (default `false`), and
/// `migrate_backup_dir` (default `None`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenOptions {
    pub config: EngineConfig,
    /// Open with the pinned default embedder. Requires the `default-embedder`
    /// feature; without it the open fails with an `Embedder` error.
    pub use_default_embedder: bool,
    /// Create a fresh database if `path` does not exist or is zero-length
    /// (default `true`). When `false`, opening a missing or zero-length path
    /// fails with `ErrorKind::DatabaseNotFound` without creating database or
    /// lock files.
    pub create_if_missing: bool,
    /// Opt-in offline schema migration before opening (`HITL-1`; default `false`).
    /// When `true`, [`Self::migrate_backup_dir`] must also be set or open fails
    /// closed without mutating the database.
    pub migrate: bool,
    /// Explicit backup directory required when [`Self::migrate`] is `true`.
    /// Must not equal the live database's parent directory.
    pub migrate_backup_dir: Option<PathBuf>,
}

impl Default for OpenOptions {
    fn default() -> Self {
        Self {
            config: EngineConfig::default(),
            use_default_embedder: false,
            create_if_missing: true,
            migrate: false,
            migrate_backup_dir: None,
        }
    }
}

impl OpenOptions {
    /// Set the caller-scope isolation policy on [`Self::config`].
    #[must_use]
    pub fn with_scope_policy(mut self, scope_policy: ScopePolicy) -> Self {
        self.config.scope_policy = scope_policy;
        self
    }

    /// Set whether `Engine::open` creates a fresh database when `path` is missing.
    #[must_use]
    pub fn with_create_if_missing(mut self, create_if_missing: bool) -> Self {
        self.create_if_missing = create_if_missing;
        self
    }

    /// Set the WAL durability sync mode on [`Self::config`].
    #[must_use]
    pub fn with_sync_mode(mut self, sync_mode: SyncMode) -> Self {
        self.config.sync_mode = Some(sync_mode);
        self
    }

    /// Opt in to standing offline migration before opening, writing the single
    /// verified pre-chain backup into `backup_dir` (`HITL-1`).
    #[must_use]
    pub fn with_migrate(mut self, backup_dir: impl Into<PathBuf>) -> Self {
        self.migrate = true;
        self.migrate_backup_dir = Some(backup_dir.into());
        self
    }
}

/// Either filter form `search` accepts, as Python and TypeScript do.
#[derive(Clone, Debug, PartialEq)]
pub enum SearchFilterArg {
    Search(SearchFilter),
    /// Lowered with `Filter::to_search_filter`; a `Json` term is `InvalidFilter`.
    Unified(Filter),
}

impl From<SearchFilter> for SearchFilterArg {
    fn from(filter: SearchFilter) -> Self {
        Self::Search(filter)
    }
}

impl From<Filter> for SearchFilterArg {
    fn from(filter: Filter) -> Self {
        Self::Unified(filter)
    }
}

impl SearchFilterArg {
    pub(crate) fn lower(self) -> Result<SearchFilter> {
        let filter = match self {
            Self::Search(filter) => filter,
            Self::Unified(filter) => {
                guard::filter(&filter)?;
                filter.to_search_filter()?
            }
        };
        guard::search_filter(&filter)?;
        Ok(filter)
    }
}

/// `Engine::search` options. `alpha` defaults to 0.3 and `pool_n` to
/// `rerank_depth`; `limit` must be in `1..=100`. `snippet: Some(..)` fills
/// `SearchResult::snippets` (EP-17); `None` is the plain search.
///
/// Another crate cannot build it with a struct expression:
///
/// ```compile_fail,E0639
/// let _ = fathomdb_sdk::SearchOptions { limit: 5, ..Default::default() };
/// ```
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct SearchOptions {
    pub filter: Option<SearchFilterArg>,
    pub rerank_depth: usize,
    pub use_graph_arm: bool,
    pub alpha: Option<f64>,
    pub pool_n: Option<usize>,
    pub explain: bool,
    pub view: ReadView,
    pub limit: usize,
    pub snippet: Option<SnippetOptions>,
    pub graph_seed: GraphSeedMode,
    pub graph_seed_k: usize,
    pub graph_edge_kinds: Vec<String>,
    pub graph_edge_predicates: Vec<PropertyPredicate>,
    /// Opt-in agent search hints attached to `SearchResult.hints` (default `false`).
    pub hints: bool,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            filter: None,
            rerank_depth: 0,
            use_graph_arm: false,
            alpha: None,
            pool_n: None,
            explain: false,
            view: ReadView::default(),
            limit: 10,
            snippet: None,
            graph_seed: GraphSeedMode::GraphFts,
            graph_seed_k: DEFAULT_GRAPH_SEED_K,
            graph_edge_kinds: Vec::new(),
            graph_edge_predicates: Vec::new(),
            hints: false,
        }
    }
}

/// `Engine::search_text_only` options; `snippet` as in [`SearchOptions`].
///
/// Another crate cannot build it with a struct expression:
///
/// ```compile_fail,E0639
/// let _ = fathomdb_sdk::TextSearchOptions { limit: 5, ..Default::default() };
/// ```
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct TextSearchOptions {
    /// Closed metadata predicates, applied before candidate collection.
    pub filter: Option<SearchFilter>,
    pub view: ReadView,
    pub limit: usize,
    pub snippet: Option<SnippetOptions>,
}

impl Default for TextSearchOptions {
    fn default() -> Self {
        Self { filter: None, view: ReadView::default(), limit: 10, snippet: None }
    }
}

/// `Engine::search_projected_text` options.
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectedTextSearchOptions {
    pub filter: Option<SearchFilter>,
    pub view: ReadView,
    pub limit: usize,
}

impl Default for ProjectedTextSearchOptions {
    fn default() -> Self {
        Self { filter: None, view: ReadView::default(), limit: 10 }
    }
}

/// `Engine::search_frozen` options; defaults as [`SearchOptions`]. Snippet
/// options are presentation, not part of the frozen context.
///
/// Another crate cannot build it with a struct expression:
///
/// ```compile_fail,E0639
/// let _ = fathomdb_sdk::FrozenSearchOptions { limit: 5, ..Default::default() };
/// ```
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct FrozenSearchOptions {
    pub rerank_depth: usize,
    pub use_graph_arm: bool,
    pub alpha: Option<f64>,
    pub pool_n: Option<usize>,
    pub explain: bool,
    pub limit: usize,
    pub snippet: Option<SnippetOptions>,
    pub graph_seed: GraphSeedMode,
    pub graph_seed_k: usize,
    pub graph_edge_kinds: Vec<String>,
    pub graph_edge_predicates: Vec<PropertyPredicate>,
    /// Opt-in agent search hints attached to `SearchResult.hints` (default `false`).
    pub hints: bool,
}

impl Default for FrozenSearchOptions {
    fn default() -> Self {
        Self {
            rerank_depth: 0,
            use_graph_arm: false,
            alpha: None,
            pool_n: None,
            explain: false,
            limit: 10,
            snippet: None,
            graph_seed: GraphSeedMode::GraphFts,
            graph_seed_k: DEFAULT_GRAPH_SEED_K,
            graph_edge_kinds: Vec::new(),
            graph_edge_predicates: Vec::new(),
            hints: false,
        }
    }
}

/// `graph::search_expand` / `Engine::search_expand_frozen` options.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchExpandOptions {
    pub search_limit: usize,
    /// Optional lifecycle and validity view (`None` = strict default view).
    /// Accepted by `graph::search_expand`; `Engine::search_expand_frozen` takes
    /// its view from `FrozenReadContextV1` and rejects a non-`None` override.
    pub view: Option<ReadView>,
}

impl Default for SearchExpandOptions {
    fn default() -> Self {
        Self { search_limit: 10, view: None }
    }
}

impl SearchExpandOptions {
    /// Set the lifecycle and validity [`ReadView`] for [`crate::graph::search_expand`].
    #[must_use]
    pub fn with_view(mut self, view: ReadView) -> Self {
        self.view = Some(view);
        self
    }
}

/// `read::list` options. `predicates` and `filter` are mutually exclusive.
#[derive(Clone, Debug, PartialEq)]
pub struct ListOptions {
    pub predicates: Vec<Predicate>,
    pub filter: Option<Filter>,
    pub limit: usize,
    pub view: Option<ReadView>,
}

impl Default for ListOptions {
    fn default() -> Self {
        Self { predicates: Vec::new(), filter: None, limit: 100, view: None }
    }
}

/// `graph::neighbors` options; `direction` defaults to `Both`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NeighborsOptions {
    pub direction: TraversalDirection,
    pub view: Option<ReadView>,
}

impl Default for NeighborsOptions {
    fn default() -> Self {
        Self { direction: TraversalDirection::Both, view: None }
    }
}

/// [`crate::rerank`] options: `alpha` defaults to 0.3, `pool_n` to `rerank_depth`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RerankOptions {
    pub alpha: Option<f64>,
    pub pool_n: Option<usize>,
}
